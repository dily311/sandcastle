import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type { StoryRecordV1_Serialize as Story } from "$/lib/bindings";
import { createMockTransport } from "$/lib/ipc/mockTransport";
import { setStorageNamespace } from "$/lib/storageNamespace";
import { createPictures } from "./pictures";
import { createSpeech } from "./speech.svelte";
import { createApp } from "./state.svelte";
import { createUnsent, draftKey, EMPTY } from "./unsent.svelte";
import { createWrites } from "./writes";

beforeEach(() => localStorage.clear());
afterEach(() => {
	vi.unstubAllGlobals();
	vi.restoreAllMocks();
});

describe("보류 중인 메타데이터 쓰기", () => {
	it("에포크가 바뀌면 이 기기에서 앞서 보여 준 값이 엔진 값을 덮지 않는다", async () => {
		let epoch = 1;
		const writes = createWrites(() => String(epoch));
		let finish!: () => void;
		const slow = writes.run("s", () => new Promise<void>(done => (finish = done)));
		writes.overlay("s");
		await vi.waitFor(() => expect(finish).toBeTypeOf("function"));
		expect(writes.ahead("s")).toBe(true);
		epoch++;
		writes.invalidate();
		expect(writes.ahead("s")).toBe(false);
		finish();
		await slow;
	});

	it("A로 쓰기를 보낸 뒤 B로 바뀌면, 늦게 온 A의 답은 이야기에 들어가지 않는다", async () => {
		const transport = createMockTransport();
		const app = createApp(transport);
		await app.load();
		const story = app.everyStory[0];
		const other = (await transport.commands.storyCreatePersonV1({ kind: "persona", name: "B" })).id;
		const update = transport.commands.storyUpdateV1;
		let late!: (value: Story) => void;
		const asked = vi.spyOn(transport.commands, "storyUpdateV1").mockImplementationOnce(() => new Promise(done => (late = done))).mockImplementation(update);
		const before = app.personaEpoch;
		const writing = app.patchStoryMeta(story.id, { note: "A" });
		expect(app.story(story.id)?.metaJson).toContain('"note":"A"');
		await vi.waitFor(() => expect(asked).toHaveBeenCalledOnce());
		await app.setPersona(story.id, other);
		expect(app.personaEpoch).toBeGreaterThan(before);
		late({ ...story, personaId: story.personaId, metaJson: JSON.stringify({ leaked: "A의 비밀" }), updatedAtMs: String(Date.now() + 60_000) });
		await writing;
		expect(app.story(story.id)?.personaId).toBe(other);
		expect(app.story(story.id)?.metaJson).not.toContain("A의 비밀");
		app.destroy();
	});

	it("가지 만들기는 끝에서 갈라질 때 forkSeq를 보내지 않고, 고른 메시지에서만 보낸다", async () => {
		const transport = createMockTransport();
		const app = createApp(transport);
		await app.load();
		const fork = vi.spyOn(transport.commands, "storyForkV1");
		const id = app.everyStory[0].id;
		await app.split(id, "branch");
		await app.split(id, "branch", { seq: "1" });
		expect(fork.mock.calls.map(([input]) => input.forkSeq)).toEqual([null, "1"]);
		app.destroy();
	});
});

describe("그림 캐시", () => {
	it("이야기·방마다 따로 묻고, 누가 보는지 바뀌면 그 주소를 버린다. 공용 그림은 남는다", async () => {
		const { commands } = createMockTransport();
		const get = vi.spyOn(commands, "blobGetV1").mockResolvedValue({ sha256: "a", mimeType: "image/png", dataB64: "QQ==" } as never);
		const released: string[] = [];
		vi.stubGlobal("URL", class extends URL {
			static createObjectURL = () => crypto.randomUUID();
			static revokeObjectURL = (url: string) => void released.push(url);
		});
		let epoch = 0;
		const pictures = createPictures(commands, () => epoch);
		const shared = await pictures.url("a");
		const room = await pictures.url("a", { storyId: "s", channel: "dm:yuna" });
		await pictures.url("a", { storyId: "s", channel: "scene" });
		expect(get.mock.calls.map(([input]) => [input.storyId, input.channel])).toEqual([[null, null], ["s", "dm:yuna"], ["s", "scene"]]);
		epoch++;
		pictures.forget();
		expect(released).toContain(room);
		expect(released).not.toContain(shared);
		expect(await pictures.url("a")).toBe(shared);
		await pictures.url("a", { storyId: "s", channel: "dm:yuna" });
		expect(get).toHaveBeenCalledTimes(4);
	});
});

describe("음성", () => {
	function setup() {
		const { commands } = createMockTransport();
		let release!: (value: { mimeType: string; dataBase64: string }) => void;
		const say = vi.spyOn(commands, "speechV1").mockImplementation(() => new Promise(done => (release = done)));
		const played = vi.fn();
		vi.stubGlobal("URL", class extends URL {
			static createObjectURL = () => crypto.randomUUID();
			static revokeObjectURL = vi.fn();
		});
		vi.stubGlobal("Audio", class {
			play = played;
			pause = vi.fn();
		});
		let epoch = 0;
		const speech = createSpeech(commands, () => null, { epoch: () => epoch, fence: () => ({ expectedVisibilityEpoch: String(epoch + 5), expectedRestoreGeneration: "1" }) });
		return { speech, say, played, release: () => release({ mimeType: "audio/mp3", dataBase64: "QQ==" }), bump: () => void epoch++ };
	}

	it("방과 누가 보는지를 함께 보내고, 그 사이에 페르소나가 바뀌면 재생하지 않는다", async () => {
		const { speech, say, played, release, bump } = setup();
		const saying = speech.say("k", "비밀", "yuna", { storyId: "s", channel: "dm:yuna" });
		expect(say).toHaveBeenCalledWith({ text: "비밀", personId: "yuna", storyId: "s", channel: "dm:yuna", expectedVisibilityEpoch: "5", expectedRestoreGeneration: "1" });
		bump();
		release();
		await saying;
		expect(played).not.toHaveBeenCalled();
		expect(speech.speaking).toBeNull();
	});

	it("만든 소리는 같은 에포크·방에서만 다시 쓴다", async () => {
		const { speech, say, release, bump } = setup();
		const first = speech.say("k", "안녕", "yuna", { storyId: "s", channel: "scene" });
		release();
		await first;
		await speech.say("k", "안녕", "yuna", { storyId: "s", channel: "scene" });
		expect(say).toHaveBeenCalledTimes(1);
		const elsewhere = speech.say("k", "안녕", "yuna", { storyId: "s", channel: "dm:yuna" });
		release();
		await elsewhere;
		bump();
		const later = speech.say("k", "안녕", "yuna", { storyId: "s", channel: "scene" });
		release();
		await later;
		expect(say).toHaveBeenCalledTimes(3);
	});
});

describe("쓰다 만 글", () => {
	const place = (personaId: string, restoreGeneration = "1", channel = "dm:yuna") => draftKey({ storyId: "s", channel, personaId, audience: ["yuna"], restoreGeneration });

	it("이야기·방·페르소나·상대·복원 세대마다 따로 남는다", () => {
		const unsent = createUnsent();
		unsent.write(place("a"), "A의 글", { literalDraft: true });
		expect(unsent.get(place("b"))).toBe("");
		expect(unsent.get(draftKey({ storyId: "s", channel: "dm:yuna", personaId: "a", audience: ["minji"], restoreGeneration: "1" }))).toBe("");
		expect(unsent.get(place("a", "2"))).toBe("");
		expect(createUnsent().draft(place("a"))).toMatchObject({ text: "A의 글", literalDraft: true });
	});

	it("복원으로 세대가 바뀌면 같은 이야기 id라도 예전 글은 지운다", () => {
		const unsent = createUnsent();
		unsent.write(place("a"), "복원 전");
		unsent.write(place("a", "2"), "복원 뒤");
		unsent.prune(["s"], "2");
		expect(unsent.get(place("a"))).toBe("");
		expect(unsent.get(place("a", "2"))).toBe("복원 뒤");
	});

	it("손으로 고치면 그대로 보낼 글이 아니게 되고, 비공개 표시는 직접 풀어야 한다", () => {
		const unsent = createUnsent();
		const key = place("a", "1", "scene");
		unsent.write(key, "/setvar key=x 1", { literalDraft: true, privateDraft: true, privateSourceChannel: "dm:yuna" });
		unsent.release(key);
		expect(unsent.draft(key)).toMatchObject({ literalDraft: true, privateDraft: false });
		unsent.set(key, "/setvar key=x 2");
		expect(unsent.draft(key).literalDraft).toBe(false);
		unsent.restore(key, EMPTY);
		expect(unsent.draft(key)).toEqual(EMPTY);
	});
});

describe("저장 공간이 바뀐 뒤 늦게 온 테마", () => {
	async function lateThemes(after: (app: ReturnType<typeof createApp>) => void) {
		const transport = createMockTransport();
		const list = transport.commands.libraryListV1;
		let finish!: () => void;
		vi.spyOn(transport.commands, "libraryListV1").mockImplementation(async (...args) => {
			const items = await list(...args);
			await new Promise<void>(done => (finish = done));
			return items;
		});
		const app = createApp(transport);
		await app.load();
		await vi.waitFor(() => expect(finish).toBeTypeOf("function"));
		localStorage.clear();
		after(app);
		finish();
		await new Promise(done => setTimeout(done, 0));
		return app;
	}
	afterEach(() => setStorageNamespace(""));

	it("다른 저장 공간으로 넘어갔으면 그곳의 테마를 덮지 않는다", async () => {
		const app = await lateThemes(() => setStorageNamespace("remote:other:"));
		expect(localStorage.getItem("remote:other:sandcastle.themes")).toBeNull();
		app.destroy();
	});

	it("끝낸 앱은 테마를 쓰지 않는다", async () => {
		await lateThemes(app => app.destroy());
		expect(localStorage.getItem("sandcastle.themes")).toBeNull();
	});

	it("그대로면 테마를 적는다", async () => {
		const app = await lateThemes(() => {});
		expect(localStorage.getItem("sandcastle.themes")).not.toBeNull();
		app.destroy();
	});
});
