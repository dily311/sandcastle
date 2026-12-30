import { cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/svelte";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import App from "$/app/App.svelte";
import { createMockTransport } from "$/lib/ipc/mockTransport";
import { keepPlace, placeOf } from "$/pages/story/places";
import { toasts } from "$/ui/notices.svelte";
import { setNarrow } from "../../../vitest.setup";

const STORY = "story-root";
beforeEach(() => {
	localStorage.clear();
	setNarrow(false);
	history.replaceState(null, "", `#/story/${STORY}`);
	// Typing is for the eyes. Here every line is there at once.
	vi.stubGlobal("matchMedia", ((before = window.matchMedia) => (query: string) => ({ ...before(query), matches: query.includes("reduced-motion") || before(query).matches, addEventListener() {}, removeEventListener() {} }))());
});
afterEach(() => {
	cleanup();
	vi.unstubAllGlobals();
	toasts.length = 0;
});

const variable = (key: string, more: object) => ({ key, type: "number", initial: "0", show: "relation", visibility: "public", ...more });
async function open(game: object | null = null, on = true, last = "마지막 말이다.") {
	const transport = createMockTransport();
	const { commands } = transport;
	if (on) await commands.appSettingsSetV1({ gameEnabled: true });
	for (const id of ["person-yuna", "person-minji"]) await commands.storyAddCastMemberV1(STORY, id);
	if (game) await commands.storyUpdateV1({ id: STORY, metaPatchJson: JSON.stringify({ game: { version: 1, ...game } }), expectedVisibilityEpoch: null, expectedRestoreGeneration: null });
	const say = (actorId: string, body: string, place: string | null = null) => commands.storyAppendEventV1({ storyId: STORY, channel: "scene", kind: actorId === "person-me" ? "user" : "assistant", actorId, audienceIds: ["person-me", "person-yuna"], body, place });
	await say("person-yuna", "첫 문단이다.\n\n둘째 문단이다.", "카페");
	await say("person-me", "내가 한 말.");
	await say("person-yuna", last);
	const called = { start: vi.spyOn(commands, "generateStartV1"), act: vi.spyOn(commands, "generateActionV1") };
	render(App, { transport });
	await screen.findByRole("heading", { level: 1 });
	return { commands, say, called };
}
const main = () => within(screen.getByRole("main"));
const press = async (name: string) => fireEvent.click(await main().findByRole("button", { name }));
const line = (text: string) => main().findByRole("button", { name: text });
const field = () => main().findByRole("textbox", { name: "다음에 무슨 일이 일어날까요?" });

describe("게임 화면", () => {
	it("켜기 전에는 게임으로 바꾸는 버튼이 없다", async () => {
		await open(null, false);
		await field();
		expect(screen.queryByRole("button", { name: "게임 화면으로 보기" })).toBeNull();
	});

	it("일코 모드에서는 게임으로 보던 이야기도 스토리 화면으로 나온다", async () => {
		localStorage.setItem("sandcastle.game", JSON.stringify({ version: 1, view: { [STORY]: "game" } }));
		const transport = createMockTransport();
		await transport.commands.appSettingsSetV1({ gameEnabled: true });
		await transport.commands.notifySetSettingsV1({ ...(await transport.commands.notifyGetSettingsV1()), disguiseMode: true });
		render(App, { transport });
		await screen.findByRole("heading", { level: 1 });
		await field();
		expect(screen.queryByRole("region", { name: "대사" })).toBeNull();
		expect(screen.queryByRole("button", { name: "스토리 화면으로 보기" })).toBeNull();
	});

	it("스토리와 세 게임 화면을 오가도 읽던 문장과 초안이 남고, AI를 부르지 않는다", async () => {
		const { called, commands } = await open();
		await fireEvent.input(await field(), { target: { value: "쓰다 만 글" } });
		await press("게임 화면으로 보기");
		await line("마지막 말이다.");
		expect(await field()).toHaveValue("쓰다 만 글");
		for (const seen of ["내가 한 말.", "둘째 문단이다.", "첫 문단이다."]) {
			await press("이전 대사");
			await line(seen);
		}
		expect(main().queryByRole("textbox")).toBeNull();
		await fireEvent.click(await line("첫 문단이다."));
		await line("둘째 문단이다.");
		const first = (await commands.storyTimelinePageV1({ storyId: STORY, limit: 50 })).events.find(e => e.body.startsWith("첫 문단"))!;
		await waitFor(() => expect(placeOf(STORY)).toBe(first.seq));
		await press("게임 화면 고르기");
		await fireEvent.click(await screen.findByRole("menuitemradio", { name: "라이브 스테이지" }));
		await line("둘째 문단이다.");
		await press("스토리 화면으로 보기");
		expect(await field()).toHaveValue("쓰다 만 글");
		await press("게임 화면으로 보기");
		await line("둘째 문단이다.");
		expect(called.start).not.toHaveBeenCalled();
		expect(called.act).not.toHaveBeenCalled();
	});

	it("스토리에서 다른 곳을 읽었으면 게임은 그곳에서 이어진다", async () => {
		const { commands } = await open();
		const mine = (await commands.storyTimelinePageV1({ storyId: STORY, limit: 50 })).events.find(e => e.body === "내가 한 말.")!;
		await field();
		keepPlace(STORY, mine.seq);
		await press("게임 화면으로 보기");
		await line("내가 한 말.");
	});

	it("보낸 말은 한 번만 쌓이고, 받은 답을 첫 문장부터 읽는다", async () => {
		const { called, commands } = await open();
		await press("게임 화면으로 보기");
		await fireEvent.input(await field(), { target: { value: "안녕, 유나" } });
		await press("보내기");
		await waitFor(() => expect(called.start).toHaveBeenCalledTimes(1));
		await main().findByRole("button", { name: /ready to continue/ }, { timeout: 4000 });
		const { events } = await commands.storyTimelinePageV1({ storyId: STORY, limit: 50 });
		expect(events.filter(e => e.body === "안녕, 유나")).toHaveLength(1);
		expect(await field()).toHaveValue("");
	});

	it("선택지는 이야기의 끝에서만 나오고, 고르면 그 말을 보낸다", async () => {
		const { called } = await open(null, true, "갈래?\n\n<Choice>간다</Choice><Choice>남는다</Choice>");
		await press("게임 화면으로 보기");
		await line("갈래?");
		await press("이전 대사");
		await line("내가 한 말.");
		expect(main().queryByRole("group", { name: "선택지" })).toBeNull();
		await fireEvent.click(await line("내가 한 말."));
		await fireEvent.click(within(await main().findByRole("group", { name: "선택지" })).getByRole("button", { name: "간다" }));
		await waitFor(() => expect(called.start).toHaveBeenCalledTimes(1));
		expect(called.start.mock.calls[0][0]).toMatchObject({ userMessageBody: "간다" });
	});
});

describe("장소와 상태", () => {
	const places = { placeAliases: { "그 카페": "카페" }, scenes: [{ id: "sea", title: "바다", place: "바다", when: [], brief: "", next: [] }] };
	it("지도에서 고른 장소와 사람으로 대화가 시작되고, 보낸 말에 장소가 남는다", async () => {
		const { called, commands } = await open(places);
		localStorage.setItem("sandcastle.game", "{}");
		await press("게임 화면으로 보기");
		await press("게임 화면 고르기");
		await fireEvent.click(await screen.findByRole("menuitemradio", { name: "장소 지도" }));
		await press("바다");
		const spot = within(await main().findByRole("region", { name: "바다" }));
		await fireEvent.click(spot.getByRole("checkbox", { name: "Minji" }));
		await fireEvent.click(spot.getByRole("button", { name: "여기서 만나기" }));
		await line("바다에서 Yuna를 만난다.");
		expect(called.start).not.toHaveBeenCalled();
		expect(await commands.sceneAbsentGetV1(STORY)).toEqual(["person-minji"]);
		await fireEvent.input(await field(), { target: { value: "바람이 분다" } });
		await press("보내기");
		await waitFor(() => expect(called.start).toHaveBeenCalledTimes(1));
		expect(called.start.mock.calls[0][0]).toMatchObject({ place: "바다", speakerIds: ["person-yuna"] });
		await fireEvent.click(await main().findByRole("button", { name: "지도로" }));
		await main().findByRole("list", { name: "장소" });
	});

	it("알려도 되는 값만 화면에 보이고, 선물은 소지품에서 한 번만 빠진다", async () => {
		const { called, commands } = await open({ variables: [variable("호감도", { initial: "7" }), variable("비밀", { initial: "13", visibility: "system" }), variable("가방", { type: "list", initial: '["목도리","책"]', show: "bag", visibility: "private" })] });
		await press("게임 화면으로 보기");
		await main().findByText("호감도 7");
		expect(main().queryByText(/비밀/)).toBeNull();
		await press("게임 화면 고르기");
		await fireEvent.click(await screen.findByRole("menuitemradio", { name: "라이브 스테이지" }));
		await press("선물");
		const dialog = within(await screen.findByRole("dialog", { name: "선물" }));
		await fireEvent.click(await dialog.findByRole("radio", { name: "목도리" }));
		await fireEvent.click(dialog.getByRole("button", { name: /에게 건네기/ }));
		await line("Yuna에게 목도리를 건넸다.");
		const bag = (await commands.storyVariablesV1(STORY, null, "scene")).variables.find(v => v.key === "가방")!;
		expect(JSON.parse(JSON.parse(bag.valueJson))).toEqual(["책"]);
		expect(called.start).not.toHaveBeenCalled();
	});

	it("무대를 만지면 정해 둔 말로 답하고, 이야기에는 남지 않는다", async () => {
		const transport = createMockTransport();
		await transport.commands.appSettingsSetV1({ gameEnabled: true });
		await transport.commands.storyAddCastMemberV1(STORY, "person-yuna");
		const gameStage = { version: 1, mediaClips: [], hitZones: [{ id: "z", label: "머리", x: 0, y: 0, width: 0.5, height: 0.5, clip: null, lines: ["왜?"] }] };
		await transport.commands.storyUpdatePersonV1({ id: "person-yuna", metaJson: JSON.stringify({ gameStage }) });
		localStorage.setItem("sandcastle.game", JSON.stringify({ version: 1, view: { [STORY]: "game" }, template: { [STORY]: "live" } }));
		await transport.commands.storyAppendEventV1({ storyId: STORY, channel: "scene", kind: "assistant", actorId: "person-yuna", audienceIds: ["person-me", "person-yuna"], body: "여기 있어." });
		history.replaceState(null, "", `#/story/${STORY}`);
		const [written, asked] = [vi.spyOn(transport.commands, "storyAppendEventV1"), vi.spyOn(transport.commands, "generateStartV1")];
		render(App, { transport });
		await screen.findByRole("heading", { level: 1 });
		await press("머리");
		await main().findByText("왜?");
		await press("촬영 모드");
		expect(main().queryByRole("navigation", { name: "행동" })).toBeNull();
		await press("촬영 모드 끝내기");
		await main().findByRole("navigation", { name: "행동" });
		expect(written).not.toHaveBeenCalled();
		expect(asked).not.toHaveBeenCalled();
	});
});
