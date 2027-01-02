import { cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/svelte";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { createMockTransport } from "$/lib/ipc/mockTransport";
import { toasts } from "$/ui/notices.svelte";
import { setNarrow } from "../../vitest.setup";
import App from "./App.svelte";

beforeEach(() => {
	history.replaceState(null, "", "#/");
	localStorage.clear();
	setNarrow(false);
});
afterEach(() => {
	cleanup();
	toasts.length = 0;
});
async function open(hash: string, transport = createMockTransport()) {
	history.replaceState(null, "", hash);
	render(App, { transport });
	await screen.findByRole("navigation", { name: "화면" });
	const main = within(hash.startsWith("#/settings") ? await screen.findByRole("dialog", { name: "설정" }) : screen.getByRole("main"));
	const press = async (name: string | RegExp) => fireEvent.click(await main.findByRole("button", { name }));
	const choose = async (menu: string, ...items: string[]) => {
		await press(menu);
		for (const name of items) await fireEvent.click(await main.findByRole("menuitem", { name }));
	};
	return { transport, main, press, choose };
}
const saved = { timeout: 2000 };

it("같은 이름의 로어북은 덮어쓸 항목을 선택하기 전까지 변경되지 않는다", async () => {
	const transport = createMockTransport();
	const existing = await transport.commands.libraryUpsertV1({ kind: "lorebook", name: "same.json", scope: "global", enabled: true, sortOrder: 0, dataJson: JSON.stringify({ entries: [{ content: "old" }] }) });
	const { main } = await open("#/world", transport);
	await main.findByRole("button", { name: "항목 추가" });
	const event = new Event("drop", { bubbles: true, cancelable: true });
	Object.assign(event, { dataTransfer: { types: ["Files"], files: [new File(['{"entries":{"0":{"uid":0,"key":["a"],"content":"new"}}}'], "same.json", { type: "application/json" })] } });
	screen.getByRole("main").querySelector("[data-region=main]")!.dispatchEvent(event);
	const dialog = within(await screen.findByRole("dialog", { name: "같은 이름의 항목이 있습니다" }));
	expect(dialog.getByRole("button", { name: "덮어쓰기" })).toBeDisabled();
	expect((await transport.commands.libraryListV1("lorebook", false)).find(item => item.id === existing.id)?.dataJson).toContain("old");
	await fireEvent.click(dialog.getByRole("button", { name: /기존 항목 선택/ }));
	await fireEvent.click(await screen.findByRole("option", { name: /same.json/ }));
	await fireEvent.click(dialog.getByRole("button", { name: "덮어쓰기" }));
	await waitFor(async () => expect((await transport.commands.libraryListV1("lorebook", false)).filter(item => item.name === "same.json").map(i => [i.id, i.dataJson])).toEqual([[existing.id, expect.stringContaining("new")]]));
});

describe("라이브러리의 글", () => {
	it("문서를 쓰면 저절로 저장되고, 내용으로도 찾는다", async () => {
		const { transport, main, press, choose } = await open("#/library");
		await fireEvent.click(await main.findByRole("tab", { name: "문서" }));
		await choose("항목 추가", "새로 만들기");
		await fireEvent.input(await main.findByRole("textbox", { name: "내용" }), { target: { value: "항구의 등대는 밤 열 시에 꺼진다." } });
		await waitFor(async () => expect(JSON.parse((await transport.commands.libraryListV1("document", false))[0].dataJson).text).toContain("등대"), saved);
		location.hash = "#/library";
		await press("검색");
		await fireEvent.input(await main.findByRole("searchbox"), { target: { value: "등대는" } });
		expect(within(main.getByRole("list", { name: "문서" })).getByText("새 문서")).toBeInTheDocument();
	});

	it("유저 스크립트는 켠 것만 이야기의 + 메뉴에 나오고, 누를 때만 실행된다", async () => {
		const transport = createMockTransport();
		const add = (name: string, enabled: boolean) => transport.commands.libraryUpsertV1({ kind: "user_script", name, scope: "global", enabled, sortOrder: 0, dataJson: JSON.stringify({ code: "/setvar key=체력 40 | /echo 쉬었다", about: "" }) });
		await add("휴식", true);
		await add("꺼 둔 것", false);
		const { main, choose } = await open("#/story/story-root", transport);
		await main.findByText(/meet at the bookstore/);
		await fireEvent.click(await main.findByRole("button", { name: "추가" }));
		await fireEvent.click(await main.findByRole("menuitem", { name: "유저 스크립트" }));
		expect(main.queryByRole("menuitem", { name: "꺼 둔 것" })).toBeNull();
		expect(screen.queryByText("쉬었다")).toBeNull();
		await fireEvent.click(main.getByRole("menuitem", { name: "휴식" }));
		expect(await screen.findByText("쉬었다")).toBeInTheDocument();
		void choose;
	});

	it("파일에서 가져온 스크립트는 꺼진 채 들어온다", async () => {
		const { transport, main, choose } = await open("#/library");
		await fireEvent.click(await main.findByRole("tab", { name: "유저 스크립트" }));
		vi.spyOn(HTMLInputElement.prototype, "click").mockImplementationOnce(function (this: HTMLInputElement) {
			Object.defineProperty(this, "files", { value: [new File(['{"code":"/echo 안녕","about":"인사"}'], "인사.json")] });
			this.onchange?.(new Event("change"));
		});
		await choose("항목 추가", "파일에서 가져오기…");
		await waitFor(async () => {
			const [item] = await transport.commands.libraryListV1("user_script", false);
			expect(item).toMatchObject({ name: "인사", enabled: false });
			expect(JSON.parse(item.dataJson)).toEqual({ code: "/echo 안녕", about: "인사" });
		});
	});

	it("월드인포는 메뉴에 따로 있고 라이브러리에는 없다", async () => {
		const { main } = await open("#/library");
		await main.findByRole("tab", { name: "이미지" });
		expect(main.getAllByRole("tab").map(tab => tab.textContent?.trim())).toEqual(["이미지", "문서", "유저 스크립트"]);
		await fireEvent.click(within(screen.getByRole("navigation", { name: "화면" })).getByRole("link", { name: "월드인포" }));
		expect(await main.findByRole("list", { name: "월드인포" })).toBeInTheDocument();
	});
});

describe("목록 모양", () => {
	it("카드와 목록을 바꾸면 다시 열어도 그대로다", async () => {
		const first = await open("#/stories");
		await first.press("목록으로 보기");
		const grid = async (main: typeof first.main) => (await main.findByRole("link", { name: "Bookstore Saturday" })).closest("ul")!;
		expect(await grid(first.main)).toHaveClass("list");
		cleanup();
		const again = await open("#/stories");
		expect(await grid(again.main)).toHaveClass("list");
		await again.press("카드로 보기");
		expect(await grid(again.main)).toHaveClass("cards");
	});

	it("여러 이야기를 골라 한 번 묻고 지운다. 고르는 동안에는 열리지 않는다", async () => {
		const transport = createMockTransport();
		for (const title of ["하나", "둘", "셋"]) await transport.commands.storyCreateV1({ title, personaId: null, clockDriver: "manual", initialClockAtMs: "0" });
		const { main, press } = await open("#/stories", transport);
		await main.findByRole("link", { name: "하나" });
		await press("여러 개 선택");
		for (const name of ["하나", "둘"]) await fireEvent.click(await main.findByRole("button", { name }));
		expect(location.hash).toBe("#/stories");
		expect(within(main.getByRole("toolbar", { name: "여러 개 선택" })).getByRole("status")).toHaveTextContent("2");
		await press("삭제");
		await fireEvent.click(within(await screen.findByRole("dialog", { name: "2개를 삭제할까요?" })).getByRole("button", { name: "삭제" }));
		await waitFor(() => expect(main.queryByRole("link", { name: "하나" })).toBeNull());
		expect(main.getByRole("link", { name: "셋" })).toBeInTheDocument();
		expect(main.getByRole("link", { name: "Bookstore Saturday" })).toBeInTheDocument();
	});
});

describe("옆 패널", () => {
	async function panel(tab: string, transport = createMockTransport()) {
		const opened = await open("#/story/story-root", transport);
		const side = within(await screen.findByRole("complementary", { name: "이야기 정보" }));
		await fireEvent.click(side.getByRole("tab", { name: tab }));
		return { ...opened, side };
	}
	/** Types the command in the field of the story, which gives its place to the agent. */
	async function agent(transport = createMockTransport(), words = "/agent") {
		const opened = await open("#/story/story-root", transport);
		const field = await opened.main.findByRole("textbox", { name: "다음에 무슨 일이 일어날까요?" });
		await opened.main.findByText(/meet at the bookstore/);
		await fireEvent.input(field, { target: { value: words } });
		await fireEvent.submit(field.closest("form")!);
		await opened.main.findByRole("log", { name: "에이전트" });
		return opened;
	}
	it("에이전트에게 물으면 답이 남고, 이야기에는 들어가지 않는다", async () => {
		const { transport, main } = await agent();
		const events = async () => (await transport.commands.storyTimelinePageV1({ storyId: "story-root" })).events.length;
		const before = await events();
		const asked = vi.spyOn(transport.commands, "asideGenerateV1");
		await fireEvent.input(main.getByRole("textbox", { name: "질문하기" }), { target: { value: "서점은 어디야?" } });
		await fireEvent.click(main.getByRole("button", { name: "보내기" }));
		expect(await main.findByText(/부탁한 글/)).toBeInTheDocument();
		expect(asked).toHaveBeenCalledTimes(1);
		expect(asked.mock.calls[0][0]).toMatchObject({ withStory: true, system: "Answer about the story, apart from it." });
		expect(asked.mock.calls[0][0].request).toContain("[Question]\n서점은 어디야?");
		expect(await events()).toBe(before);
		const [chat] = await transport.commands.libraryListV1("agent_chat", false);
		expect(chat).toMatchObject({ name: "서점은 어디야?", scope: "story", scopeId: "story-root" });
		expect(JSON.parse(chat.dataJson).talks.map((x: { own: boolean }) => x.own)).toEqual([true, false]);
	});
	it("답을 받지 못하면 알리고, 다시 누를 때만 다시 묻는다", async () => {
		const transport = createMockTransport();
		const asked = vi.spyOn(transport.commands, "asideGenerateV1").mockRejectedValueOnce({ code: "X", message: "" });
		const { main } = await agent(transport);
		await fireEvent.input(main.getByRole("textbox", { name: "질문하기" }), { target: { value: "누가 왔어?" } });
		await fireEvent.click(main.getByRole("button", { name: "보내기" }));
		const alert = within(await main.findByRole("alert"));
		expect(asked).toHaveBeenCalledTimes(1);
		await fireEvent.click(alert.getByRole("button"));
		expect(await main.findByText(/부탁한 글/)).toBeInTheDocument();
		expect(asked).toHaveBeenCalledTimes(2);
		expect(main.getAllByText("누가 왔어?").length).toBeGreaterThan(0);
	});
	it("/agent 뒤에 쓴 질문은 바로 묻고, 돌아가면 이야기가 그대로 있다", async () => {
		const transport = createMockTransport();
		const asked = vi.spyOn(transport.commands, "asideGenerateV1");
		const { main, press } = await agent(transport, "/agent 누가 왔어?");
		expect(await main.findByText(/부탁한 글/)).toBeInTheDocument();
		expect(asked).toHaveBeenCalledTimes(1);
		expect(main.queryByText(/meet at the bookstore/)).toBeNull();
		await press("이야기로 돌아가기");
		expect(await main.findByText(/meet at the bookstore/)).toBeInTheDocument();
		expect(await main.findByRole("textbox", { name: "다음에 무슨 일이 일어날까요?" })).toHaveValue("");
		expect(asked).toHaveBeenCalledTimes(1);
	});
	it("월드인포 화면에 파일을 놓으면 가져온다", async () => {
		const transport = createMockTransport();
		const brought = vi.spyOn(transport.commands, "tavernImportV1");
		const { main } = await open("#/world", transport);
		await main.findByRole("button", { name: "항목 추가" });
		const event = new Event("drop", { bubbles: true, cancelable: true });
		Object.assign(event, { dataTransfer: { types: ["Files"], files: [new File(['{"entries":{}}'], "등대.json", { type: "application/json" })] } });
		screen.getByRole("main").querySelector("[data-region=main]")!.dispatchEvent(event);
		await waitFor(() => expect(brought).toHaveBeenCalledTimes(1));
		expect(brought.mock.calls[0][0]).toMatchObject({ fileName: "등대.json", scope: "global" });
	});
	it("오른쪽 탭에는 에이전트가 없다", async () => {
		const { side } = await panel("기억");
		expect(side.queryByRole("tab", { name: "에이전트" })).toBeNull();
	});
	it("기억 지도에서 기억을 찾고, 인물 관계로 바꿔 본다", async () => {
		const { side } = await panel("기억");
		await fireEvent.click(await side.findByRole("button", { name: "3D" }));
		const map = within(await screen.findByRole("dialog", { name: "기억 지도" }));
		const space = map.getByRole("application");
		expect(space.querySelectorAll(".point").length).toBeGreaterThan(1);
		await fireEvent.input(map.getByRole("searchbox"), { target: { value: "scarf" } });
		await waitFor(() => expect(space.querySelectorAll(".point:not(.away)").length).toBeLessThan(space.querySelectorAll(".point").length));
		await fireEvent.keyDown(screen.getByRole("dialog"), { key: "Escape" });
		await fireEvent.click(map.getByRole("button", { name: "닫기" }));
		await fireEvent.click(side.getByRole("button", { name: "관계도" }));
		expect(await within(await screen.findByRole("dialog", { name: "관계도" })).findByRole("button", { name: /Me/ })).toBeInTheDocument();
	});
});

describe("모양", () => {
	it("화면 모양, 대사 표시, 이름 줄을 고르면 화면에 적힌다", async () => {
		const { transport, main } = await open("#/settings/theme");
		const pick = async (name: string, value: string) => fireEvent.change(await main.findByRole("combobox", { name }), { target: { value } });
		await pick("메시지 스타일", "script");
		await pick("대사 표시", "underline");
		await pick("이름 줄", "marker");
		await waitFor(() => expect(document.documentElement.dataset).toMatchObject({ messages: "script", speech: "underline", names: "marker" }));
		await waitFor(async () => expect((await transport.commands.appSettingsGetV1()).messageLook).toMatchObject({ style: "script", speech: "underline", names: "marker" }));
	});
	it("표지 그림 스위치는 큰 그림이 있는 테마에만 있다", async () => {
		const { main } = await open("#/settings/theme");
		await main.findByRole("button", { name: "테마: 버터" });
		expect(main.queryByRole("switch", { name: "표지 그림" })).toBeNull();
		await fireEvent.click(main.getByRole("button", { name: "테마: 버터" }));
		await fireEvent.click(main.getByRole("option", { name: "꽃 입장권" }));
		await fireEvent.click(await main.findByRole("switch", { name: "표지 그림" }));
		await waitFor(() => expect(document.documentElement.dataset.picture).toBe("off"));
	});
});
