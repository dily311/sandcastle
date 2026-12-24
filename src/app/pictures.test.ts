import { cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/svelte";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { createMockTransport } from "$/lib/ipc/transport";
import { toasts } from "$/ui/notices.svelte";
import { setNarrow } from "../../vitest.setup";
import App from "./App.svelte";

beforeEach(() => {
	history.replaceState(null, "", "#/story/story-root");
	localStorage.clear();
	setNarrow(false);
	URL.createObjectURL ??= () => "blob:picture";
});
afterEach(() => {
	cleanup();
	toasts.length = 0;
	vi.restoreAllMocks();
});

async function open() {
	const transport = createMockTransport();
	await transport.commands.storyAddCastMemberV1("story-root", "person-yuna");
	const shas: string[] = [];
	for (const dataB64 of ["c2Vh", "aGls"]) shas.push((await transport.commands.blobPutV1({ mimeType: "image/png", dataB64 })).sha256);
	render(App, { transport });
	await screen.findByRole("textbox", { name: "다음에 무슨 일이 일어날까요?" });
	const main = within(screen.getByRole("main"));
	await main.findByText(/meet at the bookstore/);
	return { transport, main, shas };
}
async function attach(main: Awaited<ReturnType<typeof open>>["main"]) {
	await fireEvent.click(main.getByRole("button", { name: "추가" }));
	await fireEvent.click(await main.findByRole("menuitem", { name: "이미지 첨부" }));
	return within(await screen.findByRole("dialog", { name: "이미지 고르기" }));
}
const tiles = (picker: Awaited<ReturnType<typeof attach>>) => within(picker.getByRole("tabpanel")).getAllByRole("button", { pressed: false });

describe("이미지 고르기와 크게 보기", () => {
	it("고르는 창은 늘 저장된 이미지부터 보이고, 누르면 올리지 않고 바로 붙는다", async () => {
		const { transport, main } = await open();
		const upload = vi.spyOn(transport.commands, "blobPutV1");
		let picker = await attach(main);
		expect(picker.getByRole("tab", { name: "저장된 이미지" })).toHaveAttribute("aria-selected", "true");
		await waitFor(() => expect(tiles(picker).length).toBeGreaterThanOrEqual(2));
		await fireEvent.click(picker.getByRole("tab", { name: "에셋" }));
		await fireEvent.click(picker.getByRole("button", { name: "창 닫기" }));
		await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
		picker = await attach(main);
		expect(picker.getByRole("tab", { name: "저장된 이미지" })).toHaveAttribute("aria-selected", "true");
		await waitFor(() => expect(tiles(picker).length).toBeGreaterThanOrEqual(2));
		await fireEvent.click(tiles(picker)[0]);
		expect(await main.findByRole("button", { name: "이미지 제거" })).toBeInTheDocument();
		expect(upload).not.toHaveBeenCalled();
	});

	it("보낸 이미지를 누르면 크게 보이고, 화살표로 넘기고, 뒤로 가기는 그것만 닫는다", async () => {
		const { transport, shas } = await open();
		await transport.commands.storyAppendEventV1({ storyId: "story-root", channel: "scene", kind: "message", actorId: "person-me", audienceIds: ["person-me", "person-yuna"], body: "사진", metaJson: JSON.stringify({ attachments: shas }) });
		cleanup();
		render(App, { transport });
		await screen.findByRole("navigation", { name: "화면" });
		const again = within(screen.getByRole("main"));
		const pictures = await again.findAllByRole("button", { name: /크게 보기$/ });
		expect(pictures).toHaveLength(2);
		await fireEvent.click(pictures[0]);
		const view = await screen.findByRole("dialog", { name: "크게 보기" });
		expect(within(view).getByText("1 / 2")).toBeInTheDocument();
		await fireEvent.keyDown(view, { key: "ArrowRight" });
		expect(within(view).getByText("2 / 2")).toBeInTheDocument();
		expect(window.sandcastleBack!()).toBe(true);
		await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
		expect(again.getByText("사진")).toBeInTheDocument();
	});
});

describe("사이드바 너비", () => {
	const drag = async (handle: HTMLElement, by: number) => {
		await fireEvent(handle, new MouseEvent("pointerdown", { bubbles: true, cancelable: true, clientX: 300 }));
		await fireEvent(handle, new MouseEvent("pointermove", { bubbles: true, clientX: 300 + by }));
		await fireEvent(handle, new MouseEvent("pointerup", { bubbles: true, clientX: 300 + by }));
	};
	const handles = () => ["왼쪽 사이드바 너비", "오른쪽 사이드바 너비"].map(name => screen.getByRole("separator", { name }));
	const width = (handle: HTMLElement) => Number(handle.getAttribute("aria-valuenow"));

	it("양쪽 모두 끌어서 늘리고 줄이고, 다시 열어도 그대로이고, 두 번 누르면 처음 너비다", async () => {
		vi.stubGlobal("innerWidth", 1920);
		await open();
		const [left, right] = handles();
		const first = [width(left), width(right)];
		await drag(left, 40);
		await drag(right, -60);
		expect([width(left), width(right)]).toEqual([first[0] + 40, first[1] + 60]);
		await drag(left, -20);
		await drag(right, 20);
		expect([width(left), width(right)]).toEqual([first[0] + 20, first[1] + 40]);
		cleanup();
		await open();
		const again = handles();
		expect(again.map(width)).toEqual([first[0] + 20, first[1] + 40]);
		await fireEvent.dblClick(again[0]);
		expect(width(again[0])).toBe(first[0]);
		vi.unstubAllGlobals();
	});

	it("아무리 늘려도 가운데는 360px보다 좁아지지 않는다", async () => {
		vi.stubGlobal("innerWidth", 1100);
		await open();
		const [left, right] = handles();
		await drag(left, 900);
		await drag(right, -900);
		expect(width(left) + width(right)).toBeLessThanOrEqual(1100 - 360);
		vi.unstubAllGlobals();
	});
});

describe("이미지 카드", () => {
	it("설정은 탭으로 나뉘고, 복사와 저장은 어느 탭에서나 보인다", async () => {
		const { main } = await open();
		await fireEvent.contextMenu(main.getByText(/meet at the bookstore/));
		await fireEvent.click(await main.findByRole("menuitem", { name: "이미지 카드" }));
		const card = within(await screen.findByRole("dialog", { name: "이미지 카드" }));
		for (const name of ["배경", "디자인", "글자", "내용"]) {
			await fireEvent.click(card.getByRole("tab", { name }));
			expect(card.getAllByRole("tab", { selected: true })).toHaveLength(1);
			expect(card.getByRole("tabpanel", { name })).toBeInTheDocument();
			expect(card.getByRole("button", { name: "저장" })).toBeInTheDocument();
			expect(card.getByRole("button", { name: "복사" })).toBeInTheDocument();
		}
	});
});

describe("대화 모양", () => {
	const page = () => document.querySelector<HTMLElement>("[data-style]")!;
	it("메시지 모양과 스킨을 고르면 이 이야기의 본문만 바뀌고, 처음대로 돌릴 수 있다", async () => {
		const { transport, main } = await open();
		const side = within(screen.getByRole("complementary", { name: "이야기 정보" }));
		await fireEvent.click(side.getByRole("tab", { name: "테마" }));
		expect(page().dataset.style).toBe("novel");
		await fireEvent.click(side.getByRole("button", { name: /^메시지:/ }));
		await fireEvent.click(await screen.findByRole("option", { name: "메신저" }));
		await fireEvent.click(side.getByRole("button", { name: /^스킨:/ }));
		await fireEvent.click(await screen.findByRole("option", { name: "조선" }));
		await waitFor(() => expect(page().dataset.style).toBe("messenger"), { timeout: 3000 });
		expect(screen.getByRole("main")).toHaveAttribute("data-skin", "joseon");
		expect(side.getByRole("tab", { name: "테마" }).closest("[data-skin]")).toBeNull();
		const saved = (await transport.commands.storyListV1(false)).find(s => s.id === "story-root")!;
		expect(JSON.parse(saved.metaJson).look).toMatchObject({ style: "messenger", skin: "joseon" });
		await fireEvent.click(side.getByRole("button", { name: "초기화" }));
		await waitFor(() => expect(page().dataset.style).toBe("novel"), { timeout: 3000 });
		expect(screen.getByRole("main")).not.toHaveAttribute("data-skin");
		expect(main.getByText(/meet at the bookstore/)).toBeInTheDocument();
	});
	it("대사만 있는 문단 옆에 얼굴이 서고, 얼굴은 글에 섞이지 않는다", async () => {
		const { transport } = await open();
		await transport.commands.storyAppendEventV1({ storyId: "story-root", channel: "scene", kind: "message", actorId: "person-yuna", audienceIds: ["person-me", "person-yuna"], body: "비가 왔다.\n\n“어서 와.”" });
		cleanup();
		render(App, { transport });
		const line = (await screen.findByText("“어서 와.”")).closest("p")!;
		expect(line.querySelector("[data-letter]")).not.toBeNull();
		expect(line.textContent?.trim()).toBe("“어서 와.”");
		expect(screen.getByText("비가 왔다.").querySelector("[data-letter]")).toBeNull();
	});
	it("장면 사이의 문자는 한 줄로 접혀 있고, 누르면 그 자리에서 펼쳐진다", async () => {
		const { transport } = await open();
		await transport.commands.storyAppendEventV1({ storyId: "story-root", channel: "scene", kind: "message", actorId: "person-yuna", audienceIds: ["person-me", "person-yuna"], body: "왔네." });
		cleanup();
		render(App, { transport });
		await screen.findByText("왔네.");
		expect(screen.queryByText(/Let's move to 5pm/)).toBeNull();
		await fireEvent.click(screen.getByRole("button", { name: "문자와 통화 1개" }));
		expect(screen.getByText(/Let's move to 5pm/)).toBeInTheDocument();
	});
});

describe("좁은 화면", () => {
	it("메뉴는 아래에서 올라오는 판으로 열리고, 뒤로 가기는 판만 닫는다", async () => {
		setNarrow(true);
		const { main } = await open();
		await fireEvent.click(main.getByRole("button", { name: "추가" }));
		expect(await main.findByRole("menuitem", { name: "이미지 첨부" })).toBeInTheDocument();
		expect(window.sandcastleBack!()).toBe(true);
		await waitFor(() => expect(main.queryByRole("menuitem", { name: "이미지 첨부" })).toBeNull());
		expect(main.getByText(/meet at the bookstore/)).toBeInTheDocument();
	});
});
