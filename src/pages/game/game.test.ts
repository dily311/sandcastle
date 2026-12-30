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

const variable = (key: string, more: object) => ({ key, type: "number", initial: "0", show: "status", visibility: "public", ...more });
async function open(game: object | null = null, on = true, last = "마지막 말이다.") {
	const transport = createMockTransport();
	const { commands } = transport;
	await commands.appSettingsSetV1({ gameEnabled: on, statusPlace: "inline" });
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
/** The view of a story is chosen in the overview beside it. */
async function show(name: "스토리" | "비주얼 노벨" | "라이브 스테이지" | "장소 지도") {
	const side = within(await screen.findByRole("complementary", { name: "이야기 정보" }));
	await fireEvent.click(await side.findByRole("button", { name: /^보기: / }));
	await fireEvent.click(await screen.findByRole("option", { name }));
}
const line = (text: string) => main().findByRole("button", { name: text });
const field = () => main().findByRole("textbox", { name: "다음에 무슨 일이 일어날까요?" });

describe("게임 화면", () => {
	it("켜기 전에는 게임으로 바꾸는 버튼이 없다", async () => {
		await open(null, false);
		await field();
		await screen.findByRole("button", { name: /^프리셋/ });
		expect(screen.queryByRole("button", { name: /^보기: / })).toBeNull();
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
		expect(screen.queryByRole("button", { name: /^보기: / })).toBeNull();
	});

	it("스토리와 세 게임 화면을 오가도 읽던 문장과 초안이 남고, AI를 부르지 않는다", async () => {
		const { called, commands } = await open();
		await fireEvent.input(await field(), { target: { value: "쓰다 만 글" } });
		await show("비주얼 노벨");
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
		await show("라이브 스테이지");
		await line("둘째 문단이다.");
		await show("스토리");
		expect(await field()).toHaveValue("쓰다 만 글");
		await show("비주얼 노벨");
		await line("둘째 문단이다.");
		expect(called.start).not.toHaveBeenCalled();
		expect(called.act).not.toHaveBeenCalled();
	});

	it("스토리에서 다른 곳을 읽었으면 게임은 그곳에서 이어진다", async () => {
		const { commands } = await open();
		const mine = (await commands.storyTimelinePageV1({ storyId: STORY, limit: 50 })).events.find(e => e.body === "내가 한 말.")!;
		await field();
		keepPlace(STORY, mine.seq);
		await show("비주얼 노벨");
		await line("내가 한 말.");
	});

	it("보낸 말은 한 번만 쌓이고, 받은 답을 첫 문장부터 읽는다", async () => {
		const { called, commands } = await open();
		await show("비주얼 노벨");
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
		await show("비주얼 노벨");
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
		await show("장소 지도");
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
		await press("더 보기");
		await fireEvent.click(await screen.findByRole("menuitem", { name: "지도로" }));
		await main().findByRole("list", { name: "장소" });
	});

	it("상태는 스토리와 같은 상태창으로 보고, 선물은 소지품에서 한 번만 빠진다", async () => {
		const { called, commands } = await open({ variables: [variable("호감도", { initial: "7" }), variable("비밀", { initial: "13", show: "hidden" }), variable("가방", { type: "list", initial: '["목도리","책"]', show: "bag", visibility: "private" })] });
		await show("비주얼 노벨");
		const status = within(await main().findByRole("group", { name: "상태창" }));
		expect(status.getByText("호감도").nextElementSibling).toHaveTextContent("7");
		expect(status.queryByText("비밀")).toBeNull();
		await show("라이브 스테이지");
		await press("추가");
		await fireEvent.click(await screen.findByRole("menuitem", { name: "선물" }));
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
		await press("더 보기");
		await fireEvent.click(await screen.findByRole("menuitem", { name: "촬영 모드" }));
		await waitFor(() => expect(main().queryByRole("region", { name: "대사" })).toBeNull());
		await press("촬영 모드 끝내기");
		await main().findByRole("region", { name: "대사" });
		expect(written).not.toHaveBeenCalled();
		expect(asked).not.toHaveBeenCalled();
	});

	it("장면과 엔딩을 목록에서 고치고, 진단을 보고, 엔딩에 닿은 것을 읽는다", async () => {
		const { commands, called } = await open();
		await show("비주얼 노벨");
		await fireEvent.click(await screen.findByRole("button", { name: "게임 설정" }));
		const settings = within(await screen.findByRole("dialog", { name: "게임 설정" }));
		await fireEvent.click(await settings.findByRole("button", { name: "연애 시뮬레이션 틀 넣기" }));
		await settings.findByRole("group", { name: "호감도" });
		await fireEvent.click(settings.getByRole("radio", { name: "장면" }));
		await fireEvent.click(await settings.findByRole("button", { name: "가까워지는 날들 위로" }));
		const saved = async () => JSON.parse((await commands.storyListV1(false)).find(s => s.id === STORY)!.metaJson).game;
		await waitFor(async () => expect((await saved()).scenes.map((s: { id: string }) => s.id)).toEqual(["closer", "first", "answer"]));
		await fireEvent.click(settings.getByRole("button", { name: "대답 장면 제거" }));
		await waitFor(async () => expect((await saved()).scenes.find((s: { id: string }) => s.id === "closer").next).toEqual([]));
		await fireEvent.click(settings.getByRole("radio", { name: "엔딩" }));
		await fireEvent.click(await settings.findByRole("button", { name: "엔딩 추가" }));
		await fireEvent.click(settings.getByRole("radio", { name: "진단" }));
		await settings.findByText("조건이 없어 닿지 않습니다.", { exact: false });
		await fireEvent.click(settings.getByRole("button", { name: "닫기" }));
		await commands.storyVariablesSetV1(STORY, [{ key: "호감도", valueJson: "95" }], "scene", null, null, null);
		await show("스토리");
		await field();
		await show("비주얼 노벨");
		await main().findByText("엔딩: 함께");
		expect(called.start).not.toHaveBeenCalled();
	});

	it("챕터의 연출은 부를 횟수를 먼저 보여 주고, 누른 뒤에만 채운다", async () => {
		const { commands } = await open();
		const asked = vi.spyOn(commands, "stageDirectV1");
		await show("비주얼 노벨");
		await fireEvent.click(await screen.findByRole("button", { name: "게임 설정" }));
		const settings = within(await screen.findByRole("dialog", { name: "게임 설정" }));
		await fireEvent.click(settings.getByRole("radio", { name: "연출" }));
		await settings.findByText("시작하면 AI를 1번 부릅니다.", { exact: false });
		expect(asked).not.toHaveBeenCalled();
		await fireEvent.click(settings.getByRole("button", { name: "연출 채우기" }));
		await settings.findByText("밤바다");
		expect(asked).toHaveBeenCalledTimes(1);
		await waitFor(() => expect(settings.getByRole("button", { name: "연출 채우기" })).toBeDisabled());
		const staged = async () => (await commands.storyTimelinePageV1({ storyId: STORY, channel: "scene", limit: 50 })).events.filter(e => JSON.parse(e.metaJson).stage);
		expect((await staged()).length).toBeGreaterThan(2);
		await fireEvent.click(settings.getByRole("button", { name: "AI 연출 지우기" }));
		await waitFor(async () => expect(await staged()).toHaveLength(0));
	});

	it("대사 하나의 연출을 직접 고치면 잠긴 채로 남는다", async () => {
		const { commands } = await open();
		await show("비주얼 노벨");
		await line("마지막 말이다.");
		await press("더 보기");
		const direct = await screen.findByRole("menuitem", { name: "이 대사의 연출" });
		await waitFor(() => expect(direct).toBeEnabled());
		await fireEvent.click(direct);
		const dialog = within(await screen.findByRole("dialog", { name: "이 대사의 연출" }));
		await fireEvent.click(dialog.getByRole("checkbox", { name: "Yuna" }));
		await fireEvent.change(dialog.getByRole("combobox", { name: "Yuna의 자리" }), { target: { value: "left" } });
		await fireEvent.click(dialog.getByRole("button", { name: "저장" }));
		await waitFor(async () => {
			const last = (await commands.storyTimelinePageV1({ storyId: STORY, channel: "scene", limit: 50 })).events.at(-1)!;
			expect(JSON.parse(last.metaJson).stage.cues).toEqual([{ textOffset: 0, transition: "fade", locked: true, characters: [{ personId: "person-yuna", name: "Yuna", expression: "", position: "left" }] }]);
		});
	});
});
