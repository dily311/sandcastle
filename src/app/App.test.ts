import { cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/svelte";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { createMockTransport, fixtures } from "$/lib/ipc/mockTransport";
import { toasts } from "$/ui/notices.svelte";
import { setNarrow } from "../../vitest.setup";
import { keepPlace } from "$/pages/story/places";
import { t } from "$/i18n/index.svelte";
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

const nav = () => screen.findByRole("navigation", { name: "화면" });
const list = async () => {
	await fireEvent.click(within(await nav()).getByRole("link", { name: "대화" }));
	return within(await screen.findByRole("region", { name: "대화" }));
};
const story = async () => (await list()).findByRole("link", { name: "Bookstore Saturday" });

/** What can be done with the open story is behind the + of the field. */
const aboutStory = async (item: string) => {
	const main = within(screen.getByRole("main"));
	await fireEvent.click(await main.findByRole("button", { name: "추가" }));
	await fireEvent.click(await main.findByRole("menuitem", { name: "이 대화" }));
	const found = await main.findAllByRole(/^읽기/.test(item) ? "menuitemradio" : "menuitem", { name: item });
	await fireEvent.click(found.at(-1)!);
};
/** From one section of the settings to another. */
const setting = async (name: string) => {
	await fireEvent.click(within(await screen.findByRole("navigation", { name: "설정 목록" })).getByRole("link", { name }));
};

/** Opens the advanced disclosure on the current settings screen without closing it on repeated visits. */
const advanced = async (name = "고급 설정") => {
	const summary = await screen.findByText(name, { selector: "summary span" });
	if (!summary.closest("details")?.open) await fireEvent.click(summary);
};

/** What the settings ask is the next screen of their window. */
const asked = () =>
	waitFor(() => {
		const screens = screen.getByRole("dialog", { name: "설정" }).querySelectorAll<HTMLElement>("[role=dialog]");
		expect(screens).not.toHaveLength(0);
		return [...screens].at(-1)!;
	});
const answered = () => waitFor(() => expect(document.querySelector("dialog [role=dialog]")).toBeNull());

describe("앱 뼈대", () => {
	it("열면 이야기 목록이 보이고, 고르면 가운데와 오른쪽 칸이 그 이야기로 바뀐다", async () => {
		render(App, { transport: createMockTransport() });
		await fireEvent.click(await story());
		expect(await screen.findByRole("heading", { level: 1, name: "Bookstore Saturday" })).toBeInTheDocument();
		expect(within(await nav()).getByRole("link", { name: "대화" })).toHaveAttribute("aria-current", "page");
		expect(await screen.findByRole("complementary", { name: "이야기 정보" })).toBeInTheDocument();
		await fireEvent.click(within(await nav()).getByRole("link", { name: "홈" }));
		await waitFor(() => expect(screen.queryByRole("complementary", { name: "이야기 정보" })).toBeNull());
	});

	it("갈라진 이야기는 목록에 없고, 열면 메뉴의 이야기가 골라져 있다", async () => {
		history.replaceState(null, "", "#/story/story-fork-b");
		render(App, { transport: createMockTransport() });
		expect(await screen.findByRole("heading", { level: 1, name: "Bookstore Saturday (Alt)" })).toBeInTheDocument();
		expect(within(await nav()).getByRole("link", { name: "대화" })).toHaveAttribute("aria-current", "page");
		expect(screen.queryByRole("link", { name: /Alt/ })).toBeNull();
		await fireEvent.click(within(await nav()).getByRole("link", { name: "대화" }));
		expect(await within(screen.getByRole("main")).findByRole("link", { name: "Bookstore Saturday" })).toBeInTheDocument();
	});

	it("넓은 화면에서 접은 칸은 다시 열어도 접혀 있다", async () => {
		const first = render(App, { transport: createMockTransport() });
		await nav();
		await fireEvent.click(screen.getByRole("button", { name: "왼쪽 사이드바 닫기" }));
		expect(screen.queryByRole("navigation", { name: "화면" })).toBeNull();
		first.unmount();
		render(App, { transport: createMockTransport() });
		expect(await screen.findByRole("button", { name: "왼쪽 사이드바 열기" })).toBeInTheDocument();
		expect(screen.queryByRole("navigation", { name: "화면" })).toBeNull();
	});

	it("사이드바 윗줄의 버튼으로 찾고, 이전 화면과 다음 화면을 오간다. 접어도 같은 버튼이 있다", async () => {
		render(App, { transport: createMockTransport() });
		const button = (name: string) => screen.getByRole("button", { name });
		await nav();
		const row = ["설정", "왼쪽 사이드바 닫기", "통합검색", "이전 화면", "다음 화면"].map(button);
		expect(row[0].querySelector("img")).toBeInTheDocument();
		for (const [i, one] of row.slice(1).entries()) expect(row[i].compareDocumentPosition(one)).toBe(Node.DOCUMENT_POSITION_FOLLOWING);
		expect(button("이전 화면")).toBeDisabled();
		expect(button("다음 화면")).toBeDisabled();
		await list();
		await fireEvent.click(within(await nav()).getByRole("link", { name: "라이브러리" }));
		await fireEvent.click(button("이전 화면"));
		await screen.findByRole("region", { name: "대화" });
		expect(location.hash).toBe("#/stories");
		await fireEvent.click(button("왼쪽 사이드바 닫기"));
		await fireEvent.click(button("다음 화면"));
		await screen.findByRole("heading", { level: 1, name: "라이브러리" });
		expect(button("다음 화면")).toBeDisabled();
		// Another way from here leaves nothing ahead.
		await fireEvent.click(button("이전 화면"));
		await screen.findByRole("region", { name: "대화" });
		await fireEvent.click(await screen.findByRole("link", { name: "Bookstore Saturday" }));
		await screen.findByRole("heading", { level: 1, name: "Bookstore Saturday" });
		expect(button("다음 화면")).toBeDisabled();
		await fireEvent.click(button("이전 화면"));
		await waitFor(() => expect(button("다음 화면")).toBeEnabled());
		location.hash = "#/phone";
		await waitFor(() => expect(button("다음 화면")).toBeDisabled());
		await fireEvent.click(button("통합검색"));
		expect(await screen.findByRole("dialog", { name: "통합검색" })).toBeInTheDocument();
	});

	it("폰에서는 서랍으로 열리고, 뒤로 가기는 화면이 아니라 서랍을 닫는다", async () => {
		setNarrow(true);
		history.replaceState(null, "", "#/library");
		render(App, { transport: createMockTransport() });
		await screen.findByRole("heading", { level: 1, name: "라이브러리" });
		expect(screen.queryByRole("navigation", { name: "화면" })).toBeNull();
		await fireEvent.click(screen.getByRole("button", { name: "왼쪽 사이드바 열기" }));
		await nav();
		history.back();
		await waitFor(() => expect(screen.queryByRole("navigation", { name: "화면" })).toBeNull());
		expect(screen.getByRole("heading", { level: 1, name: "라이브러리" })).toBeInTheDocument();
	});

	it("폰의 서랍에서 이야기를 고르면 서랍이 닫히고, 뒤로 가면 있던 화면이다", async () => {
		setNarrow(true);
		history.replaceState(null, "", "#/library");
		render(App, { transport: createMockTransport() });
		await fireEvent.click(await screen.findByRole("button", { name: "왼쪽 사이드바 열기" }));
		await fireEvent.click(await story());
		expect(await screen.findByRole("heading", { level: 1, name: "Bookstore Saturday" })).toBeInTheDocument();
		expect(screen.queryByRole("navigation", { name: "화면" })).toBeNull();
		history.back();
		await screen.findByRole("region", { name: "대화" });
		history.back();
		expect(await screen.findByRole("heading", { level: 1, name: "라이브러리" })).toBeInTheDocument();
	});

	it("설정은 보던 화면 위에 창으로 뜨고, 닫으면 그 화면이 그대로 있다", async () => {
		history.replaceState(null, "", "#/story/story-root");
		const transport = createMockTransport();
		await transport.commands.storyAddCastMemberV1("story-root", "person-yuna");
		render(App, { transport });
		await nav();
		const main = within(screen.getByRole("main"));
		const field = await main.findByRole("textbox", { name: "다음에 무슨 일이 일어날까요?" });
		await fireEvent.input(field, { target: { value: "쓰다 만 글" } });
		expect(within(await nav()).queryByRole("link", { name: "설정" })).toBeNull();
		await fireEvent.click(screen.getByRole("button", { name: "설정" }));
		const window = within(await screen.findByRole("dialog", { name: "설정" }));
		expect(field).toBeInTheDocument();
		await setting("대화");
		await fireEvent.click(await window.findByRole("button", { name: "상태창 관리" }));
		await window.findByRole("heading", { level: 2, name: "상태창" });
		// Out by one with each press: the page inside, and then the window.
		await fireEvent.keyDown(screen.getByRole("dialog"), { key: "Escape" });
		await window.findByRole("heading", { level: 2, name: "대화" });
		await fireEvent.keyDown(screen.getByRole("dialog"), { key: "Escape" });
		await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
		await waitFor(() => expect(location.hash).toBe("#/story/story-root"));
		expect(main.getByRole("textbox", { name: "다음에 무슨 일이 일어날까요?" })).toBe(field);
		expect(field).toHaveValue("쓰다 만 글");
		// It opens again where it was left.
		await fireEvent.click(screen.getByRole("button", { name: "설정" }));
		await screen.findByRole("heading", { level: 2, name: "대화" });
		// Going on at once is not undone by the way back that is still under way.
		screen.getByRole("button", { name: "설정 닫기" }).click();
		within(screen.getByRole("navigation", { name: "화면" })).getByRole("link", { name: "라이브러리" }).click();
		await screen.findByRole("heading", { level: 1, name: "라이브러리" });
		await new Promise(done => setTimeout(done, 100));
		expect(location.hash).toBe("#/library");
	});

	it("설정에서 묻는 것은 새 창이 아니라 다음 화면이고, 창을 닫아도 쓰던 글이 남는다", async () => {
		history.replaceState(null, "", "#/settings/chat");
		const transport = createMockTransport();
		render(App, { transport });
		await advanced();
		await fireEvent.click(await screen.findByRole("button", { name: "글쓰기 프롬프트 관리" }));
		const list = await screen.findByRole("dialog", { name: "글쓰기 프롬프트" });
		expect(document.querySelectorAll("dialog")).toHaveLength(1);
		await fireEvent.click(within(list).getByRole("button", { name: /^대필/ }));
		const editor = await screen.findByRole("dialog", { name: "대필" });
		await fireEvent.input(within(editor).getByRole("textbox"), { target: { value: "Mine." } });
		await fireEvent.click(screen.getByRole("button", { name: "설정 닫기" }));
		await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
		expect(location.hash).toBe("#/");
		await waitFor(async () => expect((await transport.commands.appSettingsGetV1()).utilityPrompts.ghostwrite).toBe("Mine."));
	});

	it("폰의 설정은 사이드바의 톱니로 열리고, 뒤로 가기는 안쪽부터 하나씩 닫는다", async () => {
		setNarrow(true);
		history.replaceState(null, "", "#/library");
		render(App, { transport: createMockTransport() });
		await fireEvent.click(await screen.findByRole("button", { name: "왼쪽 사이드바 열기" }));
		await fireEvent.click(await screen.findByRole("button", { name: "설정" }));
		await fireEvent.click(await screen.findByRole("link", { name: "테마" }));
		await screen.findByRole("radiogroup", { name: "시스템 테마" });
		window.sandcastleBack!();
		await screen.findByRole("navigation", { name: "설정 목록" });
		expect(screen.queryByRole("radiogroup", { name: "시스템 테마" })).toBeNull();
		window.sandcastleBack!();
		await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
		await waitFor(() => expect(location.hash).toBe("#/library"));
		expect(screen.queryByRole("navigation", { name: "화면" })).toBeNull();
	});

	it("데스크톱에서는 창 테두리 대신 창 버튼을 그리고, 설정에서 제목 표시줄로 바꾼다", async () => {
		const transport = createMockTransport();
		let full = false;
		let resized = () => {};
		const window = {
			framed: vi.fn(async () => false),
			maximized: vi.fn(async () => full),
			minimize: vi.fn(async () => {}),
			toggleMaximize: vi.fn(async () => ((full = !full), resized())),
			close: vi.fn(async () => {}),
			onResized: vi.fn(async (cb: () => void) => ((resized = cb), () => {})),
		};
		history.replaceState(null, "", "#/settings/theme");
		const shown = render(App, { transport: { ...transport, window } });
		const buttons = within(await screen.findByRole("group", { name: "창 버튼" }));
		const root = document.documentElement;
		expect(root).toHaveAttribute("data-frameless");
		// The ones that are seen lie behind the settings, and cannot be found twice.
		const seen = document.querySelector("[aria-hidden=true][role=group]");
		expect(seen).not.toBeNull();
		expect(seen!.closest("dialog")).toBeNull();
		expect(within(screen.getByRole("dialog", { name: "설정" })).queryByRole("heading", { name: "설정" })).toBeNull();
		await fireEvent.click(buttons.getByRole("button", { name: "최소화" }));
		await fireEvent.click(buttons.getByRole("button", { name: "최대화" }));
		await fireEvent.click(await buttons.findByRole("button", { name: "이전 크기로" }));
		await fireEvent.click(buttons.getByRole("button", { name: "창 닫기" }));
		expect([window.minimize, window.toggleMaximize, window.close].map(f => f.mock.calls.length)).toEqual([1, 2, 1]);
		await fireEvent.click(await screen.findByRole("switch", { name: "Windows 제목 표시줄" }));
		await waitFor(() => expect(screen.queryByRole("group", { name: "창 버튼" })).toBeNull());
		expect(root).not.toHaveAttribute("data-frameless");
		await waitFor(async () => expect((await transport.commands.appSettingsGetV1()).windowFrame).toBe(true));
		shown.unmount();

		render(App, { transport: createMockTransport() });
		await screen.findByRole("radiogroup", { name: "시스템 테마" });
		expect(screen.queryByRole("switch", { name: "Windows 제목 표시줄" })).toBeNull();
	});

	it("테마와 밝기와 언어를 고르면 바로 바뀌고 저장된다", async () => {
		const transport = createMockTransport();
		history.replaceState(null, "", "#/settings/theme");
		render(App, { transport });
		await fireEvent.click(await screen.findByRole("button", { name: "테마: 버터" }));
		await fireEvent.click(screen.getByRole("option", { name: "흰 배경" }));
		await fireEvent.click(screen.getByRole("radio", { name: "어둡게" }));
		await waitFor(() => expect(document.documentElement.dataset).toMatchObject({ theme: "white-dark" }));
		await setting("일반");
		await fireEvent.change(await screen.findByRole("combobox", { name: "언어" }), { target: { value: "en" } });
		expect(await screen.findByRole("heading", { level: 2, name: "General" })).toBeInTheDocument();
		expect(await transport.commands.appSettingsGetV1()).toMatchObject({ theme: "white", colorMode: "dark", language: "en" });
	});

	it("테마 옆의 관리를 누르면 갤러리로 가고, 카드마다 그 테마의 색을 지금 밝기로 보여 준다", async () => {
		history.replaceState(null, "", "#/settings/theme");
		const transport = createMockTransport();
		render(App, { transport });
		await fireEvent.click(await screen.findByRole("radio", { name: "어둡게" }));
		expect(screen.queryByRole("radiogroup", { name: "테마" })).toBeNull();
		await fireEvent.click(screen.getByRole("button", { name: "관리" }));
		expect(location.hash).toBe("#/settings/theme/gallery");
		const gallery = await screen.findByRole("radiogroup", { name: "테마" });
		const looks = () => [...gallery.querySelectorAll<HTMLElement>("[data-theme]")].map(e => e.dataset.theme);
		await waitFor(() => expect(looks()).toEqual(["butter-dark", "white-dark", "swiss", "watercolor", "wave-dark", "bloom-dark", "garden-dark", "ticket-dark", "dither-cloud", "pixel-dusk", "pixel-dungeon", "terminal", "kakao-dark"]));
		await fireEvent.click(within(gallery).getByRole("radio", { name: "흰 배경" }));
		await fireEvent.click(screen.getByRole("button", { name: "뒤로" }));
		expect(await screen.findByRole("button", { name: "테마: 흰 배경" })).toBeInTheDocument();
		await fireEvent.click(screen.getByRole("radio", { name: "시스템" }));
		await waitFor(async () => expect(await transport.commands.appSettingsGetV1()).toMatchObject({ theme: "white", colorMode: "system" }));
	});

	it("저장에 실패하면 원래대로 돌리고 알린다", async () => {
		const transport = createMockTransport();
		vi.spyOn(transport.commands, "appSettingsSetV1").mockRejectedValue({ code: "SETTINGS_SAVE_FAILED", message: "disk full" });
		history.replaceState(null, "", "#/settings/theme");
		render(App, { transport });
		await fireEvent.click(await screen.findByRole("button", { name: "테마: 버터" }));
		await fireEvent.click(screen.getByRole("option", { name: "흰 배경" }));
		expect(await screen.findByRole("alert")).toHaveTextContent("SETTINGS_SAVE_FAILED");
		expect(document.documentElement.dataset.theme).toBe("butter");
		expect(screen.getByRole("button", { name: "테마: 버터" })).toBeInTheDocument();
	});

	it("데스크톱의 설정은 목록과 내용이 나란히 보이고, 낱말로 찾을 수 있다", async () => {
		history.replaceState(null, "", "#/settings");
		render(App, { transport: createMockTransport() });
		const list = within(await screen.findByRole("navigation", { name: "설정 목록" }));
		expect(list.getByRole("link", { name: "일반" })).toHaveAttribute("aria-current", "page");
		expect(await screen.findByRole("switch", { name: "알림 받기" })).toBeInTheDocument();
		expect(screen.queryByRole("button", { name: "뒤로" })).toBeNull();
		await fireEvent.input(screen.getByRole("searchbox", { name: "설정 검색" }), { target: { value: "다크" } });
		expect(list.queryByRole("link", { name: "일반" })).toBeNull();
		await fireEvent.click(list.getByRole("link", { name: "테마" }));
		expect(await screen.findByRole("heading", { level: 2, name: "테마" })).toBeInTheDocument();
		expect(list.getByRole("link", { name: "테마" })).toHaveAttribute("aria-current", "page");
	});

	it("테스트용 진단 화면에는 갈 수 없다", async () => {
		history.replaceState(null, "", "#/diagnostics");
		render(App, { transport: createMockTransport() });
		await nav();
		expect(await screen.findByRole("region", { name: "이어 읽기" })).toBeInTheDocument();
		await fireEvent.click(await screen.findByRole("button", { name: "설정" }));
		await screen.findByRole("heading", { level: 2, name: "일반" });
		expect(screen.queryByText(/진단/)).toBeNull();
	});

	it("폰의 설정은 목록부터 보이고, 고르면 그 화면만, 뒤로 가면 목록이다", async () => {
		setNarrow(true);
		history.replaceState(null, "", "#/settings");
		render(App, { transport: createMockTransport() });
		await fireEvent.click(await screen.findByRole("link", { name: "테마" }));
		expect(await screen.findByRole("radiogroup", { name: "시스템 테마" })).toBeInTheDocument();
		expect(screen.queryByRole("navigation", { name: "설정 목록" })).toBeNull();
		await fireEvent.click(screen.getByRole("button", { name: "뒤로" }));
		expect(await screen.findByRole("navigation", { name: "설정 목록" })).toBeInTheDocument();
		expect(screen.queryByRole("radiogroup", { name: "시스템 테마" })).toBeNull();
	});

	describe("폰에서 밀기", () => {
		const at = (x: number, y = 300) => ({ touches: [{ clientX: x, clientY: y }] });
		async function swipe(points: [number, number?][]) {
			const main = document.querySelector("main")!;
			await fireEvent.touchStart(main, at(...points[0]));
			for (const point of points.slice(1)) await fireEvent.touchMove(main, at(...point));
			await fireEvent.touchEnd(main, { touches: [] });
		}
		const left = () => screen.queryByRole("navigation", { name: "화면" });
		const right = () => screen.queryByRole("complementary", { name: "이야기 정보" });
		async function open(hash: string) {
			setNarrow(true);
			history.replaceState(null, "", hash);
			render(App, { transport: createMockTransport() });
			await screen.findByRole("button", { name: "왼쪽 사이드바 열기" });
		}

		it("오른쪽으로 밀면 왼쪽 서랍, 왼쪽으로 밀면 오른쪽 서랍이 열리고 반대로 밀면 닫힌다", async () => {
			await open("#/story/story-root");
			await screen.findByRole("heading", { level: 1, name: "Bookstore Saturday" });
			await swipe([[150], [200], [330]]);
			await waitFor(() => expect(left()).toBeInTheDocument());
			expect(screen.getByRole("button", { name: "왼쪽 사이드바 닫기", hidden: true })).toBeInTheDocument();
			await swipe([[330], [280], [120]]);
			await waitFor(() => expect(left()).toBeNull());
			// Android's back button closes a swiped drawer, and leaves the app only from the first page.
			await swipe([[150], [200], [330]]);
			await waitFor(() => expect(left()).toBeInTheDocument());
			expect(window.sandcastleBack!()).toBe(true);
			await waitFor(() => expect(left()).toBeNull());
			expect(window.sandcastleBack!()).toBe(false);
			await swipe([[600], [500], [380]]);
			await waitFor(() => expect(right()).toBeInTheDocument());
		});

		it("조금만 밀거나 위아래로 넘기면 열리지 않는다", async () => {
			await open("#/story/story-root");
			await swipe([[150], [165], [170]]);
			await waitFor(() => expect(left()).toBeNull());
			await swipe([
				[150, 300],
				[155, 340],
				[400, 420],
			]);
			expect(left()).toBeNull();
		});

		it("오른쪽 칸이 없는 화면에서는 왼쪽으로 밀어도 아무 일이 없다", async () => {
			await open("#/");
			await swipe([[600], [500], [300]]);
			expect(right()).toBeNull();
			expect(document.querySelector(".overlay")).toBeNull();
		});
	});

	describe("공급자와 예산", () => {
		it("공급자의 복잡한 설정은 접고 이름과 모델 선택은 항상 보인다", async () => {
			history.replaceState(null, "", "#/settings/providers/prof-fake-default");
			const transport = createMockTransport();
			render(App, { transport });
			expect(await screen.findByRole("button", { name: "모델 선택" })).toBeVisible();
			expect(screen.getByRole("textbox", { name: "이름" })).toBeVisible();
			const limit = screen.getByLabelText("최대 컨텍스트 (토큰)");
			expect(limit).not.toBeVisible();
			const summary = await screen.findByText("고급 설정", { selector: "summary span" });
			await fireEvent.click(summary);
			expect(limit).toBeVisible();
			expect(screen.getByRole("combobox", { name: "추론 형식" })).toBeVisible();
			await fireEvent.input(limit, { target: { value: "64000" } });
			await fireEvent.change(limit);
			await waitFor(async () => expect((await transport.commands.providerListProfilesV1())[0].maxContextTokens).toBe(64000));
			await fireEvent.click(summary);
			expect(limit).not.toBeVisible();
		});

		it("처음 켠 사람이 키를 넣고 모델을 고른다. 단가를 모르면 적어야 한다", async () => {
			const transport = createMockTransport();
			await transport.commands.providerDeleteProfileV1("prof-fake-default");
			history.replaceState(null, "", "#/settings/providers");
			render(App, { transport });
			expect(await screen.findByText("아직 연결한 공급자가 없습니다.")).toBeInTheDocument();
			await fireEvent.click(screen.getByRole("button", { name: "공급자 추가" }));
			await fireEvent.click(await screen.findByRole("radio", { name: "OpenRouter" }));
			expect(screen.getByRole("button", { name: "연결" })).toBeDisabled();
			await fireEvent.input(screen.getByLabelText("API 키"), { target: { value: "sk-test" } });
			await fireEvent.click(screen.getByRole("button", { name: "연결" }));
			await fireEvent.click(await screen.findByRole("button", { name: "모델 선택" }));

			await fireEvent.click(await screen.findByRole("option", { name: /mock\/offered/ }));
			expect(await screen.findByText("100만 토큰당 입력 $0.10, 출력 $0.50")).toBeInTheDocument();
			const [profile] = await transport.commands.providerListProfilesV1();
			expect(profile).toMatchObject({ defaultModel: "mock/offered", maxContextTokens: 64_000, hasSecret: true });
			expect(await transport.commands.appSettingsGetV1()).toMatchObject({ defaultProfileId: profile.id });
			expect((await transport.commands.providerModelPriceV1(profile.id, "mock/offered")).source).toBe("saved");

			await fireEvent.click(screen.getByRole("button", { name: "모델 선택" }));
			await fireEvent.click(await screen.findByRole("option", { name: /mock\/unknown/ }));
			expect(await screen.findByText(/단가 정보가 없어/)).toBeInTheDocument();
			await fireEvent.input(screen.getByLabelText("입력 100만 토큰 ($)"), { target: { value: "0.2" } });
			await fireEvent.input(screen.getByLabelText("출력 100만 토큰 ($)"), { target: { value: "1" } });
			await fireEvent.change(screen.getByLabelText("출력 100만 토큰 ($)"));
			expect(await screen.findByText("100만 토큰당 입력 $0.20, 출력 $1.00")).toBeInTheDocument();
			expect((await transport.commands.providerListProfilesV1())[0].maxContextTokens).toBe(32_000);
		});

		it("키는 열쇠를 눌러야 넣을 수 있고, 이름은 한 번만 나온다", async () => {
			const transport = createMockTransport();
			const profile = await transport.commands.providerUpsertProfileV1({ name: "OpenRouter", providerKind: "openai", baseUrl: "https://openrouter.ai/api/v1", defaultModel: "mock/offered", maxContextTokens: 32000, maxOutputTokens: 1000, enabled: true });
			await transport.commands.appSettingsSetV1({ defaultProfileId: profile.id });
			history.replaceState(null, "", "#/settings/providers");
			render(App, { transport });
			await screen.findByRole("button", { name: "OpenRouter 열기" });
			const main = within(screen.getByRole("dialog", { name: "설정" }));
			expect(await main.findByText("기본")).toBeInTheDocument();
			expect(main.getByText("mock/offered")).toBeInTheDocument();
			await fireEvent.click(main.getByRole("button", { name: "OpenRouter 열기" }));
			await main.findByRole("heading", { level: 2, name: "OpenRouter" });
			expect(main.getAllByText("OpenRouter")).toHaveLength(1);
			expect(screen.queryByLabelText("새 키")).toBeNull();
			await fireEvent.click(await main.findByRole("button", { name: "API 키 추가" }));
			const dialog = within(await screen.findByRole("dialog", { name: "API 키 추가" }));
			await fireEvent.input(dialog.getByLabelText("새 키"), { target: { value: "sk-new" } });
			await fireEvent.click(dialog.getByRole("button", { name: "저장" }));
			await answered();
			expect((await transport.commands.providerListProfilesV1()).find(p => p.id === profile.id)?.hasSecret).toBe(true);
		});

		it("공급자마다 여러 API 키를 등록·별칭 변경·전환·삭제하고 오른쪽 사이드바에서도 전환한다", async () => {
			const transport = createMockTransport();
			await transport.commands.providerDeleteProfileV1("prof-fake-default");
			const profile = await transport.commands.providerUpsertProfileV1({ name: "OpenRouter", providerKind: "openai", baseUrl: "https://openrouter.ai/api/v1", defaultModel: "mock/offered", maxContextTokens: 32000, maxOutputTokens: 1000, enabled: true });
			await transport.commands.providerSetModelPriceV1(profile.id, "mock/offered", { input: 100000, output: 500000, cacheRead: null, cacheWrite: null, long: null });
			await transport.commands.appSettingsSetV1({ defaultProfileId: profile.id });
			history.replaceState(null, "", `#/settings/providers/${profile.id}`);
			render(App, { transport });

			const settings = within(await screen.findByRole("dialog", { name: "설정" }));
			await fireEvent.click(await settings.findByRole("button", { name: "API 키 추가" }));
			let dialog = within(await screen.findByRole("dialog", { name: "API 키 추가" }));
			await fireEvent.input(dialog.getByLabelText("새 키"), { target: { value: "sk-default-1" } });
			await fireEvent.click(dialog.getByRole("button", { name: "저장" }));
			expect(await settings.findByRole("radio", { name: "기본 키" })).toHaveAttribute("aria-checked", "true");

			await fireEvent.click(settings.getByRole("button", { name: "API 키 추가" }));
			dialog = within(await screen.findByRole("dialog", { name: "API 키 추가" }));
			await fireEvent.input(dialog.getByLabelText("별칭 (선택)"), { target: { value: "보조 키" } });
			await fireEvent.input(dialog.getByLabelText("새 키"), { target: { value: "sk-backup-2" } });
			await fireEvent.click(dialog.getByRole("button", { name: "저장" }));
			expect(await settings.findByRole("radio", { name: "보조 키" })).toHaveAttribute("aria-checked", "true");
			expect(settings.getByRole("radio", { name: "기본 키" })).toHaveAttribute("aria-checked", "false");

			await fireEvent.click(settings.getByRole("button", { name: "기본 키 별칭 변경" }));
			const renameDlg = within(await screen.findByRole("dialog", { name: "키 별칭 변경" }));
			await fireEvent.input(renameDlg.getByLabelText("별칭 (선택)"), { target: { value: "주력 키" } });
			await fireEvent.click(renameDlg.getByRole("button", { name: "저장" }));
			expect(await settings.findByRole("radio", { name: "주력 키" })).toBeInTheDocument();

			location.hash = "#/story/story-root";
			const side = within(await screen.findByRole("complementary", { name: "이야기 정보" }));
			await fireEvent.click(await side.findByRole("button", { name: "API 키 전환" }));
			await fireEvent.click(await screen.findByRole("menuitemradio", { name: "주력 키" }));
			await waitFor(async () => {
				const updated = (await transport.commands.providerListProfilesV1()).find(p => p.id === profile.id)!;
				expect(updated.apiKeys.find(k => k.id === updated.activeKeyId)?.label).toBe("주력 키");
			});

			location.hash = `#/settings/providers/${profile.id}`;
			const settingsAgain = within(await screen.findByRole("dialog", { name: "설정" }));
			await fireEvent.click(await settingsAgain.findByRole("button", { name: "주력 키 삭제" }));
			await waitFor(() => expect(settingsAgain.getByRole("radio", { name: "보조 키" })).toHaveAttribute("aria-checked", "true"));
		});

		it("공급자 미연결 시에도 안내 배너 없이 입력창을 유지하고 초안을 보존한다", async () => {
			const transport = createMockTransport();
			await transport.commands.providerDeleteProfileV1("prof-fake-default");
			history.replaceState(null, "", "#/story/story-root");
			render(App, { transport });
			await nav();
			const main = within(screen.getByRole("main"));
			const input = await main.findByRole("textbox", { name: "다음에 무슨 일이 일어날까요?" });
			expect(screen.queryByText(/AI를 연결하면/)).toBeNull();
			await fireEvent.input(input, { target: { value: "초안 유지 확인" } });
			await fireEvent.click(main.getByRole("button", { name: "보내기" }));
			await waitFor(() => expect(screen.getAllByRole("status").some(el => el.textContent?.includes("아직 연결한 공급자가 없습니다."))).toBe(true));
			expect(input).toHaveValue("초안 유지 확인");

			await fireEvent.click(main.getByRole("button", { name: "추가" }));
			for (const aiItem of ["대필", "이어서 응답 받기", "마지막 응답 재생성"]) {
				expect(await screen.findByRole("menuitem", { name: aiItem })).toBeDisabled();
			}
		});

		it("키가 틀리면 이유를 보여 주고 아무것도 남기지 않는다", async () => {
			const transport = createMockTransport();
			vi.spyOn(transport.commands, "providerModelCatalogV1").mockRejectedValue({ code: "PROVIDER_HTTP_ERROR", message: "PROVIDER_HTTP_ERROR", retryable: false });
			history.replaceState(null, "", "#/settings/providers/new");
			render(App, { transport });
			await fireEvent.click(await screen.findByRole("radio", { name: "Claude" }));
			await fireEvent.input(screen.getByLabelText("API 키"), { target: { value: "wrong" } });
			await fireEvent.click(screen.getByRole("button", { name: "연결" }));
			expect(await screen.findByRole("alert")).toHaveTextContent("공급자의 사용 한도를 확인해 주세요");
			expect(await transport.commands.providerListProfilesV1()).toHaveLength(1);
		});

		it("예산 한도를 정하고, 금액이 아니면 되돌린다", async () => {
			const transport = createMockTransport();
			history.replaceState(null, "", "#/settings/budget");
			render(App, { transport });
			const daily = await screen.findByLabelText("일일 한도 ($)");
			expect(daily).toHaveValue("5");
			await fireEvent.input(daily, { target: { value: "1.5" } });
			await fireEvent.change(daily);
			await waitFor(async () => expect((await transport.commands.providerGetBudgetV1()).policy.dailyLimitMicrousd).toBe("1500000"));
			await fireEvent.input(daily, { target: { value: "많이" } });
			await fireEvent.change(daily);
			await waitFor(() => expect(screen.getByLabelText("일일 한도 ($)")).toHaveValue("1.5"));
			expect(screen.queryByRole("switch")).toBeNull();
		});
	});

	describe("이야기 목록의 필터", () => {
		async function open(extras = 0) {
			const transport = createMockTransport();
			const { commands } = transport;
			for (let i = 0; i < extras; i++) await commands.storyCreatePersonV1({ kind: "character", name: `손님 ${i}` });
			const add = async (title: string, ...cast: string[]) => {
				const { id } = await commands.storyCreateV1({ title, personaId: "person-me", clockDriver: "manual", initialClockAtMs: "0" });
				for (const person of cast) await commands.storyAddCastMemberV1(id, person);
			};
			await add("등대", "person-yuna");
			await add("셋이서", "person-yuna", "person-minji");
			await add("혼잣말");
			render(App, { transport });
			await list();
			const side = within(screen.getByRole("main"));
			await side.findAllByRole("button", { name: /메뉴$/ });
			const panel = () => within(side.getByRole("dialog", { name: "필터와 정렬" }));
			const toggle = () => fireEvent.click(side.getByRole("button", { name: "필터와 정렬" }));
			/** Opens a setting's page and picks from it, then closes the panel. */
			const choose = async (setting: RegExp, ...names: string[]) => {
				await toggle();
				await fireEvent.click(panel().getByRole("button", { name: setting }));
				for (const name of names) await fireEvent.click(panel().getByRole("radio", { name }));
				await toggle();
			};
			const mine = ["등대", "셋이서", "혼잣말"];
			const titles = (group?: string) =>
				(group ? within(side.getByRole("group", { name: group })) : side)
					.queryAllByRole("link")
					.map(a => a.textContent?.trim() ?? "")
					.filter(x => mine.includes(x));
			const groups = () => side.queryAllByRole("group").map(g => within(g).getAllByRole("button")[0].textContent?.replace(/\d+/, "").trim());
			return { commands, side, panel, toggle, choose, titles, groups };
		}

		it("캐릭터로 그룹화하면 나오는 캐릭터마다 보이고, 그룹은 접힌다", async () => {
			const { side, choose, titles } = await open();
			await choose(/^그룹화 기준/, "캐릭터");
			expect(titles("Yuna 2").sort()).toEqual(["등대", "셋이서"]);
			expect(titles("Minji 1")).toEqual(["셋이서"]);
			expect(titles("등장인물 없음 2")).toEqual(["혼잣말"]);
			await fireEvent.click(side.getByRole("button", { name: "Yuna 2" }));
			expect(titles("Yuna 2")).toEqual([]);
		});

		it("그룹과 이야기를 각각 다른 기준과 방향으로 정렬한다", async () => {
			const { side, choose, titles, groups, toggle, panel } = await open();
			await toggle();
			expect(panel().queryByRole("button", { name: /^그룹 정렬 기준/ })).toBeNull();
			await toggle();
			await choose(/^그룹화 기준/, "캐릭터");
			expect(groups()).toEqual(["Minji", "Yuna", "등장인물 없음"]);
			await choose(/^그룹 정렬 기준/, "이야기 수");
			expect(groups()).toEqual(["Yuna", "Minji", "등장인물 없음"]);
			await choose(/^그룹 정렬 기준/, "오름차순");
			expect(groups()).toEqual(["Minji", "Yuna", "등장인물 없음"]);
			await choose(/^정렬 기준/, "제목");
			expect(titles("Yuna 2")).toEqual(["등대", "셋이서"]);
			await choose(/^정렬 기준/, "내림차순");
			expect(titles("Yuna 2")).toEqual(["셋이서", "등대"]);
			await choose(/^그룹화 기준/, "페르소나");
			expect(side.getByRole("group", { name: "Me 4" })).toBeInTheDocument();
		});

		it("필터는 다시 열어도 그대로고, 처음대로 돌릴 수 있다", async () => {
			const first = await open();
			await first.choose(/^캐릭터 필터/, "Minji");
			expect(first.titles()).toEqual(["셋이서"]);
			expect(first.side.getByRole("heading", { name: "Minji" })).toBeInTheDocument();
			cleanup();
			const again = await open();
			await waitFor(() => expect(again.titles()).toEqual(["셋이서"]));
			await again.toggle();
			expect(again.panel().getByRole("button", { name: /^캐릭터 필터/ })).toHaveTextContent("Minji");
			await fireEvent.click(again.panel().getByRole("button", { name: "초기화" }));
			expect(again.titles()).toHaveLength(3);
			expect(again.panel().queryByRole("button", { name: "초기화" })).toBeNull();
		});

		it("캐릭터가 많으면 이름으로 찾고, 뒤로 가기는 창부터 닫는다", async () => {
			const { side, panel, toggle, titles } = await open(30);
			await toggle();
			await fireEvent.click(panel().getByRole("button", { name: /^캐릭터 필터/ }));
			expect(panel().getAllByRole("radio").length).toBeGreaterThan(30);
			await fireEvent.input(panel().getByRole("searchbox"), { target: { value: "yun" } });
			expect(panel().getAllByRole("radio").map(r => r.textContent)).toEqual(["Yuna"]);
			await fireEvent.click(panel().getByRole("radio", { name: "Yuna" }));
			expect(panel().getByRole("button", { name: /^정렬 기준/ })).toBeInTheDocument();
			expect(titles().sort()).toEqual(["등대", "셋이서"]);
			expect(window.sandcastleBack!()).toBe(true);
			await waitFor(() => expect(side.queryByRole("dialog")).toBeNull());
		});
	});

	describe("이야기 화면", () => {
		async function open() {
			const transport = createMockTransport();
			for (const title of ["가을 편지", "하늘 등대"]) {
				await transport.commands.storyCreateV1({ title, personaId: null, clockDriver: "manual", initialClockAtMs: "0" });
			}
			history.replaceState(null, "", "#/stories");
			render(App, { transport });
			await nav();
			const page = within(screen.getByRole("main"));
			await page.findByRole("link", { name: "가을 편지" });
			return { transport, page, titles: () => page.queryAllByRole("listitem").map(li => within(li).getByRole("link").textContent) };
		}

		it("카드에 제목과 마지막 장면과 때가 보인다", async () => {
			localStorage.setItem("sandcastle.lastStory", "story-root");
			const { page } = await open();
			const cardOf = (name: string) => page.getByRole("link", { name }).closest("li")!;
			const card = cardOf("Bookstore Saturday");
			await waitFor(() => expect(card).toHaveTextContent(/bookstore/i));
			expect(card.querySelector("small")).toHaveTextContent(/^\S.*\d+일$/);
			expect(cardOf("가을 편지")).toHaveTextContent("아직 메시지가 없습니다.");
		});

		it("찾기, 필터, 정렬이 된다", async () => {
			const { page, titles } = await open();
			const choose = async (setting: RegExp, name: string) => {
				await fireEvent.click(page.getByRole("button", { name: "필터와 정렬" }));
				await fireEvent.click(page.getByRole("button", { name: setting }));
				await fireEvent.click(page.getByRole("radio", { name }));
				await fireEvent.click(page.getByRole("button", { name: "필터와 정렬" }));
			};
			await choose(/^정렬 기준/, "제목");
			expect(titles()).toEqual(["가을 편지", "하늘 등대", "Bookstore Saturday"]);
			await choose(/^이야기 종류/, "분기가 있는 이야기");
			expect(titles()).toEqual(["Bookstore Saturday"]);
			await choose(/^이야기 종류/, "전체");
			await fireEvent.click(page.getByRole("button", { name: "대화 검색" }));
			await fireEvent.input(page.getByRole("searchbox"), { target: { value: "등대" } });
			expect(titles()).toEqual(["하늘 등대"]);
			await fireEvent.input(page.getByRole("searchbox"), { target: { value: "없는 말" } });
			expect(page.getByText("조건에 맞는 대화가 없습니다.")).toBeInTheDocument();
		});

		it("새 이야기를 만들면 바로 그 이야기가 열린다", async () => {
			const { transport, page } = await open();
			await fireEvent.click(page.getByRole("button", { name: "새 대화" }));
			const dialog = within(await screen.findByRole("dialog"));
			await fireEvent.input(dialog.getByRole("textbox", { name: "제목" }), { target: { value: "첫눈" } });
			expect(dialog.queryByRole("switch", { name: "선톡 받기" })).toBeNull();
			await fireEvent.click(dialog.getByRole("checkbox", { name: /Yuna/ }));
			await fireEvent.click(dialog.getByRole("switch", { name: "선톡 받기" }));
			await fireEvent.click(dialog.getByRole("button", { name: "만들기" }));
			expect(await screen.findByRole("heading", { level: 1, name: "첫눈" })).toBeInTheDocument();
			const { id } = (await transport.commands.storyListV1(false)).find(s => s.title === "첫눈")!;
			expect((await transport.commands.scheduleGetProactivePolicyV1(id)).enabled).toBe(true);
			expect(screen.queryByRole("dialog")).toBeNull();
			expect(within(await screen.findByRole("complementary", { name: "이야기 정보" })).getByText("Me")).toBeInTheDocument();
		});
	});

	describe("이야기 쓰기", () => {
		async function open(transport = createMockTransport(), cast = ["person-yuna"]) {
			history.replaceState(null, "", "#/story/story-root");
			for (const person of cast) await transport.commands.storyAddCastMemberV1("story-root", person);
			render(App, { transport });
			await nav();
			const main = within(screen.getByRole("main"));
			await main.findByText(/meet at the bookstore/);
			const input = await main.findByRole("textbox", { name: "다음에 무슨 일이 일어날까요?" });
			return { transport, main, input, say: (value: string) => fireEvent.input(input, { target: { value } }) };
		}

		it("보낸 말에 답이 흘러나오고, 끝나면 이야기에 남는다", async () => {
			const { transport, main, input, say } = await open();
			const start = vi.spyOn(transport.commands, "generateStartV1");
			await say("같이 가자");
			await fireEvent.keyDown(input, { key: "Enter" });
			expect(await main.findByText("같이 가자")).toBeInTheDocument();
			expect(input).toHaveValue("");
			expect(await main.findByRole("article", { name: "쓰는 중…" })).toBeInTheDocument();
			expect(main.getByRole("button", { name: "멈추기" })).toBeInTheDocument();
			await waitFor(() => expect(main.queryByRole("article", { name: "쓰는 중…" })).toBeNull());
			expect(main.getAllByText(/ready to continue the scene/)).toHaveLength(1);
			const sent = start.mock.calls[0][0];
			expect(sent.userMessageBody).toBe("같이 가자");
			expect(sent.audienceIds).toEqual(expect.arrayContaining([sent.userActorId, ...sent.speakerIds]));
			expect(start).toHaveBeenCalledOnce();
		});

		it.each(["reply", "action"] as const)("shows an immediate accepted %s failure even when no running task was observed", async mode => {
			const transport = createMockTransport();
			const commands = transport.commands;
			const snapshot = commands.taskSnapshotV1;
			let failed: (typeof fixtures.snapshot.tasks)[number] | null = null;
			vi.spyOn(commands, "taskSnapshotV1").mockImplementation(async () => {
				const before = await snapshot();
				return failed ? { ...before, revision: String(BigInt(before.revision) + 1n), tasks: [failed, ...before.tasks] } : before;
			});
			const accept = async (input: { requestId: string }) => {
				const error = { code: "PROVIDER_AUTH_FAILED", message: "Auth failed", retryable: false };
				failed = {
					...fixtures.snapshot.tasks[0], id: "instant-failure", requestId: input.requestId,
					taskType: mode === "reply" ? "generate_v1" : "generate_action_v1", scopeKey: "story:story-root:scene", status: "failed",
					createdAtMs: String(Date.now()), updatedAtMs: String(Date.now()), error,
					resultText: null, attempts: [], activeAttemptId: null, keepEligibility: null,
				};
				// The worker finishes before the first state refresh, but IPC accepted it.
				return { task: { ...failed, status: "pending" as const, error: null }, deduplicated: false };
			};
			const submitted = mode === "reply" ? vi.spyOn(commands, "generateStartV1").mockImplementation(accept) : vi.spyOn(commands, "generateActionV1").mockImplementation(accept);
			const { main, say } = await open(transport);
			await say("Test instant failure");
			if (mode === "reply") await fireEvent.click(main.getByRole("button", { name: "보내기" }));
			else {
				await fireEvent.click(main.getByRole("button", { name: "추가" }));
				await fireEvent.click(await main.findByRole("menuitem", { name: "대필" }));
			}
			await waitFor(() => expect(submitted).toHaveBeenCalledOnce());
			const stopped = within(await main.findByRole("group", { name: "응답을 멈췄습니다." }));
			expect(stopped.getByRole("status")).toHaveTextContent("PROVIDER_AUTH_FAILED");
			await fireEvent.click(stopped.getByRole("button", { name: "닫기" }));
			await waitFor(() => expect(main.queryByRole("group", { name: "응답을 멈췄습니다." })).toBeNull());
		});

		it("등장인물이 없어도 이야기를 이어 간다", async () => {
			const { transport, main, say } = await open(undefined, []);
			const start = vi.spyOn(transport.commands, "generateStartV1");
			await say("숲길을 걷는다");
			await fireEvent.click(main.getByRole("button", { name: "보내기" }));
			expect(await main.findByText(/ready to continue the scene/)).toBeInTheDocument();
			expect(start.mock.calls[0][0]).toMatchObject({ speakerIds: [], groupSecretFilter: false, narrator: { view: "omniscient", focusId: null } });
			expect(start.mock.calls[0][0].audienceIds).toEqual([start.mock.calls[0][0].userActorId]);
		});

		it("빈칸으로 보내면 말없이 이어 간다. 한글을 조합하는 중의 Enter는 보내지 않는다", async () => {
			const { transport, main, input, say } = await open();
			const start = vi.spyOn(transport.commands, "generateStartV1");
			await say("안");
			await fireEvent.keyDown(input, { key: "Enter", isComposing: true });
			expect(start).not.toHaveBeenCalled();
			await say("");
			await fireEvent.click(main.getByRole("button", { name: "이어 가기" }));
			await waitFor(() => expect(start).toHaveBeenCalledOnce());
			expect(start.mock.calls[0][0]).toMatchObject({ userMessageBody: null, userActorId: null });
		});

		it("멈추면 쓰던 만큼을 남길 수 있다", async () => {
			const { main, say } = await open();
			await say("잠깐");
			await fireEvent.click(main.getByRole("button", { name: "보내기" }));
			await main.findByText(/Responding in/);
			await fireEvent.click(main.getByRole("button", { name: "멈추기" }));
			const stopped = within(await main.findByRole("group", { name: "응답을 멈췄습니다." }));
			await fireEvent.click(stopped.getByRole("button", { name: "여기까지 저장" }));
			await waitFor(() => expect(main.queryByRole("group", { name: "응답을 멈췄습니다." })).toBeNull());
			expect(main.getAllByText(/Responding in/)).toHaveLength(1);
			expect(main.getByRole("button", { name: "이어 가기" })).toBeInTheDocument();
		});

		it("AI의 생각은 쓰는 동안에도 다 쓴 뒤에도 접혀 있고, 누르면 펼쳐진다", async () => {
			const { main, say } = await open();
			await say("생각해 봐");
			await fireEvent.click(main.getByRole("button", { name: "보내기" }));
			expect((await main.findByText("생각하는 중")).closest("details")).not.toHaveAttribute("open");
			const done = await main.findByText("4초 동안 생각함");
			expect(done.closest("details")).not.toHaveAttribute("open");
			expect(main.queryByText("생각하는 중")).toBeNull();
			// It is not part of the words.
			expect(main.getByText(/Responding in/).textContent).not.toContain("They asked");
		});

		it.each([false, true])("바깥 그림은 이전 설정과 무관하게 격리된 주소에서 연다 (%s)", async externalMedia => {
			const transport = createMockTransport();
			const asked = vi.spyOn(transport.commands, "htmlViewV1").mockResolvedValue("http://htmlview.localhost/1");
			await transport.commands.storyAppendEventV1({ storyId: "story-root", channel: "scene", kind: "assistant", actorId: "person-yuna", audienceIds: ["person-me", "person-yuna"], body: "봐. ![등대](https://a.test/1.png)" });
			await transport.commands.appSettingsSetV1({ externalMedia });
			const { main } = await open(transport);
			const frame = () => main.getByTitle("등대") as HTMLIFrameElement;
			await main.findByTitle("등대");
			expect(document.body.innerHTML).not.toContain("https://a.test");
			expect(frame().srcdoc).not.toContain("data-external");
			await waitFor(() => expect(frame()).toHaveAttribute("src", "http://htmlview.localhost/1"));
			expect(frame()).toHaveAttribute("sandbox", "allow-scripts");
			expect(asked.mock.calls[0][0]).toContain("https://a.test/1.png");
		});

		it("작업에 저장된 글이 없어도 화면에 나온 만큼은 남긴다", async () => {
			const transport = createMockTransport();
			const { main, say } = await open(transport);
			await say("잠깐");
			await fireEvent.click(main.getByRole("button", { name: "보내기" }));
			await main.findByText(/Responding in/);
			const snapshot = transport.commands.taskSnapshotV1;
			transport.commands.taskSnapshotV1 = async () => {
				const all = await snapshot();
				return { ...all, tasks: all.tasks.map(t => ({ ...t, attempts: t.attempts.map(a => ({ ...a, checkpointText: null })) })) };
			};
			await fireEvent.click(main.getByRole("button", { name: "멈추기" }));
			const stopped = within(await main.findByRole("group", { name: "응답을 멈췄습니다." }));
			expect(stopped.getByText(/Responding in/)).toBeInTheDocument();
			expect(stopped.getByRole("button", { name: "여기까지 저장" })).toBeInTheDocument();
		});

		it("보내지 못하면 이유를 보여 주고 쓴 글을 돌려준다", async () => {
			const { transport, input, say } = await open();
			const start = vi.spyOn(transport.commands, "generateStartV1").mockRejectedValueOnce({ code: "BUDGET_EXCEEDED", message: "limit", retryable: false });
			await say("긴 편지");
			await fireEvent.keyDown(input, { key: "Enter" });
			expect(await screen.findByRole("alert")).toHaveTextContent("BUDGET_EXCEEDED");
			expect(input).toHaveValue("긴 편지");
			await fireEvent.keyDown(input, { key: "Enter" });
			await waitFor(() => expect(start).toHaveBeenCalledTimes(2));
			expect(start.mock.calls[1][0].requestId).toBe(start.mock.calls[0][0].requestId);
		});

		it("쓰는 동안 이야기가 바뀌면 답을 보류하고, 고르면 넣는다", async () => {
			const { main, say } = await open();
			await say("[conflict] 어디야?");
			await fireEvent.click(main.getByRole("button", { name: "보내기" }));
			const reply = () => main.getAllByRole("group", { name: "보류된 응답" }).find(g => /어디야|conflict/.test(g.textContent ?? ""))!;
			await waitFor(() => expect(reply()).toBeTruthy());
			const before = main.getAllByRole("group", { name: "보류된 응답" }).length;
			await fireEvent.click(within(reply()).getByRole("button", { name: "이야기에 추가" }));
			await waitFor(() => expect(main.queryAllByRole("group", { name: "보류된 응답" })).toHaveLength(before - 1));
			expect(main.getByText(/ready to continue the scene/)).toBeInTheDocument();
		});

		it("입력창의 + 에서 등장인물을 더하면 답할 사람을 정할 수 있다", async () => {
			const { transport, main } = await open();
			const start = vi.spyOn(transport.commands, "generateStartV1");
			await fireEvent.click(main.getByRole("button", { name: "추가" }));
			await fireEvent.click(main.getByRole("menuitem", { name: "등장인물 추가…" }));
			await fireEvent.click(within(screen.getByRole("dialog")).getByRole("button", { name: /^Minji/ }));
			const target = await main.findByRole("combobox", { name: "응답할 인물" });
			await fireEvent.change(target, { target: { value: "person-minji" } });
			await fireEvent.click(main.getByRole("button", { name: "이어 가기" }));
			await waitFor(() => expect(start).toHaveBeenCalledOnce());
			expect(start.mock.calls[0][0].speakerIds).toEqual(["person-minji"]);
		});

		it("보류된 답을 정하지 않고 닫아 두면, 다시 열 때까지 보이지 않는다", async () => {
			const { transport, main } = await open();
			const resolve = vi.spyOn(transport.commands, "generateResolveHeldDraftV1");
			const card = await main.findByRole("group", { name: "보류된 응답" });
			await fireEvent.click(within(card).getByRole("button", { name: "닫기" }));
			expect(main.queryByRole("group", { name: "보류된 응답" })).toBeNull();
			expect(resolve).not.toHaveBeenCalled();
			await fireEvent.click(within(await nav()).getByRole("link", { name: "홈" }));
			await fireEvent.click(await story());
			expect(await main.findByRole("group", { name: "보류된 응답" })).toBeInTheDocument();
		});

		it("이야기마다 모델을 고르고, 다른 이야기는 그대로다", async () => {
			const transport = createMockTransport();
			const profile = await transport.commands.providerUpsertProfileV1({ name: "내 AI", providerKind: "openai", baseUrl: "https://example.com", defaultModel: "mock/known", maxContextTokens: 32000, maxOutputTokens: 4000, enabled: true });
			await transport.commands.providerSetSecretV1(profile.id, "mock");
			const { main } = await open(transport);
			const side = within(await screen.findByRole("complementary", { name: "이야기 정보" }));
			await fireEvent.click(side.getByRole("button", { name: /^공급자:/ }));
			await fireEvent.input(side.getByRole("searchbox", { name: "검색" }), { target: { value: "내 ai" } });
			expect(side.getAllByRole("option")).toHaveLength(1);
			await fireEvent.keyDown(side.getByRole("searchbox", { name: "검색" }), { key: "Enter" });
			expect(await side.findByText("mock/known")).toBeInTheDocument();
			await fireEvent.click(side.getByRole("button", { name: /^모델:/ }));
			await fireEvent.click(await side.findByRole("option", { name: /mock\/offered/ }));
			expect(await side.findByText("mock/offered")).toBeInTheDocument();
			await fireEvent.click(side.getByRole("button", { name: "모델 추가" }));
			const form = within(side.getByRole("group", { name: "모델 추가" }));
			await fireEvent.input(form.getByRole("textbox", { name: "모델 이름" }), { target: { value: "my/tune" } });
			expect(form.getByRole("button", { name: "추가" })).toBeDisabled();
			for (const [i, price] of ["0.2", "0.8"].entries()) await fireEvent.input(form.getAllByRole("textbox")[i + 1], { target: { value: price } });
			await fireEvent.click(form.getByRole("button", { name: "추가" }));
			await fireEvent.click(await side.findByRole("button", { name: "모델: my/tune" }));
			expect(await side.findByRole("option", { name: /my\/tune/ })).toHaveAttribute("aria-selected", "true");
			await fireEvent.click(side.getByRole("option", { name: /mock\/offered/ }));
			await side.findByRole("button", { name: "모델: mock/offered" });
			const stories = await transport.commands.storyListV1(false);
			expect(stories.find(s => s.id === "story-root")!.metaJson).toContain("mock/offered");
			expect((await transport.commands.providerListProfilesV1()).every(p => p.defaultModel !== "mock/offered")).toBe(true);
		});
	});

	describe("두 메뉴", () => {
		async function open(settle = true) {
			history.replaceState(null, "", "#/story/story-root");
			const transport = createMockTransport();
			await transport.commands.storyAddCastMemberV1("story-root", "person-yuna");
			render(App, { transport });
			await nav();
			const main = within(screen.getByRole("main"));
			const input = await main.findByRole<HTMLTextAreaElement>("textbox", { name: "다음에 무슨 일이 일어날까요?" });
			const say = (value: string) => fireEvent.input(input, { target: { value } });
			const choose = async (menu: string, item: string) => {
				await fireEvent.click(main.getByRole("button", { name: menu }));
				await fireEvent.click(await main.findByRole("menuitem", { name: item }));
			};
			const quiet = () => waitFor(() => expect(main.queryByRole("button", { name: "멈추기" })).toBeNull());
			if (settle) {
				await say("가자");
				await fireEvent.click(main.getByRole("button", { name: "보내기" }));
				await main.findByText(/ready to continue the scene/);
				await quiet();
			}
			return { transport, main, input, say, choose, quiet };
		}

		it("마지막 응답을 다시 받고, 앞의 것과 넘겨 본다", async () => {
			const { main, choose, quiet } = await open();
			await choose("추가", "마지막 응답 재생성");
			expect(await main.findByText(/^Another try/)).toBeInTheDocument();
			expect(main.queryByText(/ready to continue the scene/)).toBeNull();
			await quiet();
			const tries = within(await main.findByRole("group", { name: "다른 응답" }));
			expect(tries.getByText("2 / 2")).toBeInTheDocument();
			await fireEvent.click(tries.getByRole("button", { name: "이전 응답" }));
			expect(await main.findByText(/ready to continue the scene/)).toBeInTheDocument();
			expect(await main.findByText("1 / 2")).toBeInTheDocument();
		});

		it("이어서 받으면 같은 응답이 길어진다", async () => {
			const { transport, main, choose, quiet } = await open();
			const count = async () => (await transport.commands.storyTimelinePageV1({ storyId: "story-root" })).events.length;
			const before = await count();
			await choose("추가", "이어서 응답 받기");
			expect(await main.findByText(/ready to continue the scene\. and then the rain stopped\./)).toBeInTheDocument();
			await quiet();
			expect(main.getAllByText(/and then the rain stopped/)).toHaveLength(1);
			expect(await count()).toBe(before);
		});

		it("대필은 입력칸에 쓰이고, 바꾸기 전 글로 되돌릴 수 있다", async () => {
			const { transport, input, say, choose, quiet } = await open(false);
			const act = vi.spyOn(transport.commands, "generateActionV1");
			await say("들어간다");
			await choose("추가", "대필");
			await waitFor(() => expect(input).toHaveValue("I nod and step inside."));
			await quiet();
			expect(input).toHaveValue("I nod and step inside.");
			expect(act.mock.calls[0][0].action).toEqual({ mode: "ghostwrite", hint: "들어간다" });
			await choose("추가", "이전 글로 되돌리기");
			expect(input).toHaveValue("들어간다");
		});

		it("번역은 켜는 데 동의한 뒤에만 부른다", async () => {
			const { transport, input, say, choose } = await open(false);
			const translate = vi.spyOn(transport.commands, "translateV1");
			await say("안녕");
			await choose("추가", "입력 번역");
			const dialog = within(await screen.findByRole("dialog"));
			expect(translate).not.toHaveBeenCalled();
			await fireEvent.click(dialog.getByRole("button", { name: "켜고 번역" }));
			await waitFor(() => expect(input).toHaveValue("[English] 안녕"));
			await choose("추가", "입력 번역");
			await waitFor(() => expect(translate).toHaveBeenCalledTimes(2));
			expect(screen.queryByRole("dialog")).toBeNull();
		});

		it("메시지를 여러 개 골라 지운다", async () => {
			const { main, choose } = await open();
			await choose("추가", "메시지 여러 개 삭제");
			const boxes = main.getAllByRole("checkbox", { name: "삭제할 메시지로 선택" });
			for (const box of boxes.slice(-2)) await fireEvent.click(box);
			await fireEvent.click(within(main.getByRole("toolbar", { name: "메시지 여러 개 삭제" })).getByRole("button", { name: "삭제" }));
			await waitFor(() => expect(main.queryByText(/ready to continue the scene/)).toBeNull());
			expect(main.queryByText("가자")).toBeNull();
			expect(main.getByText(/meet at the bookstore/)).toBeInTheDocument();
		});

		it("그림을 붙여 보내면 이야기에 함께 남는다", async () => {
			vi.stubGlobal("createImageBitmap", async () => ({ width: 10, height: 10, close() {} }));
			vi.spyOn(HTMLCanvasElement.prototype, "getContext").mockReturnValue({ drawImage() {} } as never);
			vi.spyOn(HTMLCanvasElement.prototype, "toBlob").mockImplementation(done => done(new Blob(["pic"], { type: "image/webp" })));
			URL.createObjectURL ??= () => "blob:picture";
			const { transport, main, choose } = await open(false);
			const start = vi.spyOn(transport.commands, "generateStartV1");
			vi.spyOn(HTMLInputElement.prototype, "click").mockImplementationOnce(function (this: HTMLInputElement) {
				Object.defineProperty(this, "files", { value: [new File(["x"], "sea.png", { type: "image/png" })] });
				this.dispatchEvent(new Event("change"));
			});
			await choose("추가", "이미지 첨부");
			await main.findByRole("button", { name: "이미지 제거" });
			await fireEvent.click(main.getByRole("button", { name: "보내기" }));
			expect(await main.findByText("그림을 보여 준다.")).toBeInTheDocument();
			expect(await main.findByRole("img", { name: "첨부한 이미지" })).toBeInTheDocument();
			expect(start.mock.calls[0][0].attachments).toHaveLength(1);
			vi.unstubAllGlobals();
		});

		it("이야기 메뉴에서 고정하고, 읽기 모드로 바꾸고, 분기와 사본을 만든다", async () => {
			const { transport, main } = await open();
			const saved = () => transport.commands.storyListV1(false);
			await aboutStory("고정");
			await waitFor(async () => expect(JSON.parse((await saved()).find(s => s.id === "story-root")!.metaJson)).toMatchObject({ pinned: true }));
			await aboutStory("읽기 모드");
			expect(main.queryByRole("textbox")).toBeNull();
			await fireEvent.click(main.getByRole("button", { name: "읽기 모드 끝내기" }));
			await aboutStory("마지막 메시지에서 분기");
			expect(await screen.findByRole("heading", { level: 1, name: "Bookstore Saturday 분기" })).toBeInTheDocument();
			await aboutStory("원래 이야기로");
			await screen.findByRole("heading", { level: 1, name: "Bookstore Saturday" });
			await aboutStory("이야기 복제");
			await screen.findByRole("heading", { level: 1, name: "Bookstore Saturday 사본" });
			const copied = await list();
			expect(copied.queryByRole("link", { name: "Bookstore Saturday 분기" })).toBeNull();
			await fireEvent.click(await copied.findByRole("link", { name: "Bookstore Saturday 사본" }));
			expect(await screen.findByRole("heading", { level: 1, name: "Bookstore Saturday 사본" })).toBeInTheDocument();
		});
	});

	describe("메시지 메뉴", () => {
		async function open(prepare?: (commands: ReturnType<typeof createMockTransport>["commands"]) => Promise<unknown>) {
			history.replaceState(null, "", "#/story/story-root");
			const transport = createMockTransport();
			await transport.commands.storyAddCastMemberV1("story-root", "person-yuna");
			await prepare?.(transport.commands);
			render(App, { transport });
			await nav();
			const main = within(screen.getByRole("main"));
			await main.findByText(/meet at the bookstore/);
			const choose = async (item: string) => {
				await fireEvent.click(await main.findByRole("button", { name: "Me 메시지 메뉴" }));
				await fireEvent.click(await main.findByRole("menuitem", { name: item }));
			};
			return { transport, main, choose };
		}

		it("메시지를 고치고, 그만두면 그대로다", async () => {
			const { main, choose } = await open();
			await choose("편집");
			const field = main.getByRole("textbox", { name: "편집" });
			expect(field).toHaveValue("Let's meet at the bookstore at 3pm.");
			await fireEvent.input(field, { target: { value: "역에서 보자" } });
			await fireEvent.click(main.getByRole("button", { name: "취소" }));
			expect(main.getByText(/meet at the bookstore/)).toBeInTheDocument();
			await choose("편집");
			await fireEvent.input(main.getByRole("textbox", { name: "편집" }), { target: { value: "역에서 보자" } });
			await fireEvent.click(main.getByRole("button", { name: "저장" }));
			expect(await main.findByText("역에서 보자")).toBeInTheDocument();
		});

		it("메시지를 오른쪽 클릭하면 그 메뉴가 뜨고, 손가락으로 누르면 뜨지 않는다", async () => {
			const { main } = await open();
			const words = main.getByText(/meet at the bookstore/);
			const long = new MouseEvent("contextmenu", { bubbles: true, cancelable: true });
			Object.assign(long, { pointerType: "touch" });
			await fireEvent(words, long);
			expect(main.queryByRole("menu")).toBeNull();
			await fireEvent.contextMenu(words, { clientX: 40, clientY: 50 });
			await fireEvent.click(await main.findByRole("menuitem", { name: "편집" }));
			expect(main.getByRole("textbox", { name: "편집" })).toHaveValue("Let's meet at the bookstore at 3pm.");
		});

		it("북마크하면 챕터 탭에 모이고, 눌러 그 자리로 가고, 지운다", async () => {
			const { main, choose } = await open();
			await choose("북마크");
			expect(await main.findByText("북마크한 메시지")).toBeInTheDocument();
			const side = within(await screen.findByRole("complementary", { name: "이야기 정보" }));
			await fireEvent.click(side.getByRole("tab", { name: "목차" }));
			const kept = within(await side.findByRole("region", { name: "시작" }));
			await kept.findByText("북마크한 메시지");
			const rows = kept.getAllByRole("listitem").length;
			await fireEvent.click(side.getByRole("button", { name: "모아 보기" }));
			await fireEvent.click(side.getByRole("menuitemradio", { name: "북마크만" }));
			await waitFor(() => expect(kept.getAllByRole("listitem").length).toBeLessThan(rows));
			await fireEvent.click(await kept.findByText("북마크한 메시지"));
			await waitFor(() => expect(main.getByText(/meet at the bookstore/).closest("[data-seq]")).toHaveClass("marked"));
			await fireEvent.click(kept.getByRole("button", { name: /삭제/ }));
			await waitFor(() => expect(main.queryByText("북마크한 메시지")).toBeNull());
		});

		it("챕터를 나누지 않은 이야기의 첫머리는 이야기 이름이 아니라 시작이다", async () => {
			const { main } = await open();
			expect(await main.findByRole("heading", { level: 2, name: "시작" })).toBeInTheDocument();
			expect(main.queryByRole("heading", { level: 2, name: "Bookstore Saturday" })).toBeNull();
			expect(screen.getByRole("heading", { level: 1, name: "Bookstore Saturday" })).toBeInTheDocument();
		});

		it("그 메시지에서 분기하고, 챕터를 시작하고, 지운다", async () => {
			const { transport, main, choose } = await open();
			await choose("여기서 챕터 시작");
			await fireEvent.click(within(await screen.findByRole("dialog")).getByRole("button", { name: "저장" }));
			expect(await main.findByRole("heading", { level: 2, name: /^Let's meet at the bo/ })).toBeInTheDocument();
			expect(main.getByText("1화")).toBeInTheDocument();
			const fork = vi.spyOn(transport.commands, "storyForkV1");
			await choose("여기서 분기");
			const ask = within(await screen.findByRole("dialog"));
			await fireEvent.input(ask.getByRole("textbox"), { target: { value: "다른 길" } });
			await fireEvent.click(ask.getByRole("button", { name: "저장" }));
			expect(await screen.findByRole("heading", { level: 1, name: "다른 길" })).toBeInTheDocument();
			expect(fork.mock.calls[0][0]).toMatchObject({ forkSeq: "1" });
			await choose("삭제");
			await fireEvent.click(within(await screen.findByRole("dialog")).getByRole("button", { name: "삭제" }));
			await waitFor(() => expect(main.queryByText(/meet at the bookstore/)).toBeNull());
		});

		it("이 응답에 쓴 기억에 찾은 옛 대화가 나오고, 누르면 그 자리로 간다", async () => {
			const { transport, main } = await open(c =>
				c.storyAppendEventV1({ storyId: "story-root", channel: "scene", kind: "assistant", actorId: "person-yuna", audienceIds: ["person-me", "person-yuna"], body: "달빛서점이었지." }),
			);
			vi.spyOn(transport.commands, "memoryGetUsedForEventV1").mockResolvedValueOnce([
				{ position: 0, memoryKind: "event", memoryId: "1", label: "Me: Let's meet at the bookstore at 3pm.", storyDate: "2026-03-01" },
			]);
			await fireEvent.click(await main.findByRole("button", { name: "Yuna 메시지 메뉴" }));
			await fireEvent.click(await main.findByRole("menuitem", { name: "이 응답에 쓴 기억" }));
			const dialog = within(await screen.findByRole("dialog", { name: "이 응답에 쓴 기억" }));
			expect(await dialog.findByText(/옛 대화/)).toBeInTheDocument();
			await fireEvent.click(dialog.getByRole("button", { name: /Let's meet at the bookstore/ }));
			expect(screen.queryByRole("dialog", { name: "이 응답에 쓴 기억" })).toBeNull();
			await waitFor(() => expect(main.getByText(/meet at the bookstore/).closest("[data-seq]")).toHaveClass("marked"));
		});

		it("답에 적힌 <note>와 <recall>은 본문과 목차에 보이지 않고, 설정에서 지시문을 고칠 수 있다", async () => {
			const { main } = await open(async c => {
				await c.storyAppendEventV1({
					storyId: "story-root",
					channel: "scene",
					kind: "assistant",
					actorId: "person-yuna",
					audienceIds: ["person-me", "person-yuna"],
					body: "달빛서점에서 보자.\n<recall>first meeting, 서점</recall>\n<note kind=\"turn\" key=\"spoiler\">민지가 곧 배신한다.</note>",
				});
			});
			expect(await main.findByText("달빛서점에서 보자.")).toBeInTheDocument();
			expect(main.queryByText(/민지가 곧 배신한다/)).toBeNull();
			expect(main.queryByText(/first meeting/)).toBeNull();

			const side = within(await screen.findByRole("complementary", { name: "이야기 정보" }));
			await fireEvent.click(side.getByRole("tab", { name: "목차" }));
			const chapterList = within(await side.findByRole("region", { name: "시작" }));
			expect(await chapterList.findByText(/달빛서점에서 보자/)).toBeInTheDocument();
			expect(chapterList.queryByText(/민지가 곧 배신한다/)).toBeNull();
			expect(chapterList.queryByText(/first meeting/)).toBeNull();

			cleanup();
			const transport = createMockTransport();
			history.replaceState(null, "", "#/settings/chat");
			render(App, { transport });
			await advanced("고급 설정 · 메모리");
			await fireEvent.click(await screen.findByRole("button", { name: "메모리 프롬프트 관리" }));
			expect(await screen.findByText("기억 떠올리기 (<recall>)")).toBeInTheDocument();
			expect(await screen.findByText("자동 메모 (<note>)")).toBeInTheDocument();
		});
	});

	it("선택지는 이야기의 끝에 있을 때만 고를 수 있고, 고른 것만 남는다", async () => {
		history.replaceState(null, "", "#/story/story-root");
		const transport = createMockTransport();
		await transport.commands.storyAddCastMemberV1("story-root", "person-yuna");
		const say = (actorId: string, body: string) => transport.commands.storyAppendEventV1({ storyId: "story-root", channel: "scene", kind: "message", actorId, audienceIds: ["person-me", "person-yuna"], body });
		await say("person-yuna", "어떻게 할까? <Choice>문을 연다</Choice><Choice>돌아간다</Choice>");
		render(App, { transport });
		await nav();
		const main = within(screen.getByRole("main"));
		await fireEvent.click(await main.findByRole("button", { name: "문을 연다" }));
		await waitFor(() => expect(main.queryByRole("button", { name: "돌아간다" })).toBeNull());
		expect(main.getByRole("button", { name: "문을 연다" })).toBeDisabled();
		const { events } = await transport.commands.storyTimelinePageV1({ storyId: "story-root" });
		expect(events.map(e => e.body)).toContain("문을 연다");
	});

	it("이야기를 폴더에 넣으면 폴더로 묶어 볼 수 있다", async () => {
		const transport = createMockTransport();
		render(App, { transport });
		await story();
		const stories = within(screen.getByRole("region", { name: "대화" }));
		await fireEvent.click(stories.getByRole("button", { name: "Bookstore Saturday 메뉴" }));
		await fireEvent.click(await stories.findByRole("menuitem", { name: "폴더로 이동…" }));
		const ask = within(await screen.findByRole("dialog"));
		await fireEvent.input(ask.getByRole("textbox"), { target: { value: "겨울" } });
		await fireEvent.click(ask.getByRole("button", { name: "이동" }));
		await waitFor(async () => expect(JSON.parse((await transport.commands.storyListV1(false)).find(s => s.id === "story-root")!.metaJson).folder).toBe("겨울"));
		localStorage.setItem("sandcastle.storyList", JSON.stringify({ group: "folder" }));
		cleanup();
		render(App, { transport });
		const folder = within(await screen.findByRole("group", { name: /겨울/ }));
		expect(folder.getByRole("link", { name: "Bookstore Saturday" })).toBeInTheDocument();
	});

	it("읽던 자리를 기억하고, 끝까지 읽었으면 끝에서 연다", async () => {
		const open = async () => {
			history.replaceState(null, "", "#/story/story-root");
			const scrolled = vi.fn();
			HTMLElement.prototype.scrollIntoView = function (this: HTMLElement) {
				scrolled(this.dataset.seq);
			};
			render(App, { transport: createMockTransport() });
			await nav();
			await within(screen.getByRole("main")).findByText(/meet at the bookstore/);
			return scrolled;
		};
		keepPlace("story-root", "1");
		const back = await open();
		await waitFor(() => expect(back).toHaveBeenCalledWith("1"));
		expect(document.querySelector(".marked")).toBeNull();
		cleanup();
		keepPlace("story-root", null);
		expect(await open()).not.toHaveBeenCalled();
		Reflect.deleteProperty(HTMLElement.prototype, "scrollIntoView");
	});

	it.each([[0, 50], [50, 50], [50, 300]])("최신 대화 %i개와 숨겨진 항목 %i개를 넘어 읽던 원문을 찾는다", async (visible, hidden) => {
		history.replaceState(null, "", "#/story/story-root");
		const transport = createMockTransport();
		const storyId = "story-root";
		keepPlace(storyId, "1");
		for (let i = 0; i < hidden + visible; i++) {
			await transport.commands.storyAppendEventV1({ storyId, channel: "scene", kind: i < hidden ? "variables" : "user", body: i < hidden ? "hidden-page" : "visible", audienceIds: [] });
		}
		render(App, { transport });
		await nav();
		const main = within(screen.getByRole("main"));
		expect(await main.findByText(/meet at the bookstore/)).toBeInTheDocument();
		expect(main.queryByText("hidden-page")).toBeNull();
	});

	it("bounds a scroll through hidden pages and resumes at the raw cursor", async () => {
		history.replaceState(null, "", "#/story/story-root");
		const transport = createMockTransport();
		const { commands } = transport;
		for (let i = 0; i < 350; i++) {
			await commands.storyAppendEventV1({ storyId: "story-root", channel: "scene", kind: i < 300 ? "variables" : "user", body: "recent", audienceIds: [] });
		}
		const page = vi.spyOn(commands, "storyTimelinePageV1");
		render(App, { transport });
		await nav();
		const main = within(screen.getByRole("main"));
		const list = (await main.findAllByText("recent"))[0].closest(".scroller")!;
		await fireEvent.scroll(list);
		await waitFor(() => expect(page.mock.calls.filter(([p]) => p.beforeSeq)).toHaveLength(5));
		expect(main.queryByText(/meet at the bookstore/)).toBeNull();
		await fireEvent.scroll(list);
		expect(await main.findByText(/meet at the bookstore/)).toBeInTheDocument();
	});

	it("대화를 찾아 그 메시지로 간다", async () => {
		history.replaceState(null, "", "#/");
		const transport = createMockTransport();
		const { events } = await transport.commands.storyTimelinePageV1({ storyId: "story-root" });
		vi.spyOn(transport.commands, "storySearchGlobalV1").mockImplementation(async ({ query }) => (query === "bookstore" ? [{ storyId: "story-root", storyTitle: "Bookstore Saturday", event: events[0] }] : []));
		render(App, { transport });
		await nav();
		await fireEvent.keyDown(window, { key: "k", code: "KeyK", ctrlKey: true });
		const ask = within(await screen.findByRole("dialog", { name: "통합검색" }));
		await fireEvent.input(ask.getByRole("searchbox"), { target: { value: "없는 말" } });
		expect(await ask.findByText("검색 결과가 없습니다.")).toBeInTheDocument();
		await fireEvent.input(ask.getByRole("searchbox"), { target: { value: "bookstore" } });
		expect(within(await ask.findByRole("list", { name: "대화" })).getByRole("button", { name: /^Bookstore Saturday/ })).toBeInTheDocument();
		await fireEvent.click(await within(await ask.findByRole("list", { name: "검색된 메시지" })).findByRole("button"));
		const main = within(screen.getByRole("main"));
		await waitFor(() => expect(main.getByText(/meet at the bookstore/).closest("[data-seq]")).toHaveClass("marked"));
	});

	it("설정에서 단축키를 새 키로 바꾸고, 겹치면 옮겨 오고, 지우고, 처음대로 되돌린다", async () => {
		history.replaceState(null, "", "#/settings/keys");
		render(App, { transport: createMockTransport() });
		const page = within(await screen.findByRole("dialog", { name: "설정" }));
		const key = (name: string) => page.getByRole("button", { name: new RegExp(`^${name}: .*바꾸기$`) });
		const give = async (name: string, press: object) => {
			await fireEvent.click(key(name));
			await fireEvent.keyDown(key(name), press);
		};
		expect(await page.findByRole("button", { name: "통합검색: Ctrl + K, 바꾸기" })).toBeInTheDocument();
		// Letters alone are for writing, and Escape leaves everything as it was, the settings too.
		await give("통합검색", { key: "ㅔ", code: "KeyP" });
		expect(page.getByRole("status")).toHaveTextContent(/^P.* 글을 쓸 때/);
		await fireEvent.keyDown(key("통합검색"), { key: "Escape", code: "Escape" });
		expect(key("통합검색")).toHaveAccessibleName("통합검색: Ctrl + K, 바꾸기");
		await give("통합검색", { key: "ㅔ", code: "KeyP", ctrlKey: true, shiftKey: true });
		expect(key("통합검색")).toHaveAccessibleName("통합검색: Ctrl + Shift + P, 바꾸기");
		await give("재생/일시정지", { key: ",", code: "Comma", ctrlKey: true });
		expect(page.getByRole("status")).toHaveTextContent("설정 열기");
		expect(key("설정 열기")).toHaveAccessibleName("설정 열기: 없음, 바꾸기");
		await fireEvent.click(page.getByRole("button", { name: "재생/일시정지 단축키 되돌리기" }));
		expect(JSON.parse(localStorage.getItem("sandcastle.keys")!)).toEqual({ search: "Ctrl+Shift+KeyP", settings: null });

		await fireEvent.click(page.getByRole("button", { name: "설정 닫기" }));
		await fireEvent.keyDown(window, { key: "k", code: "KeyK", ctrlKey: true });
		expect(screen.queryByRole("dialog", { name: "통합검색" })).toBeNull();
		await fireEvent.keyDown(window, { key: "P", code: "KeyP", ctrlKey: true, shiftKey: true });
		expect(await screen.findByRole("dialog", { name: "통합검색" })).toBeInTheDocument();
		cleanup();

		history.replaceState(null, "", "#/settings/keys");
		render(App, { transport: createMockTransport() });
		await fireEvent.click(await screen.findByRole("button", { name: "통합검색 단축키 되돌리기" }));
		expect(screen.getByRole("button", { name: "통합검색: Ctrl + K, 바꾸기" })).toBeInTheDocument();
		expect(screen.getByRole("button", { name: "통합검색 단축키 되돌리기" })).toBeDisabled();
	});

	it("글을 골라 수정을 누르면 그 자리에서 그 말만 고친다", async () => {
		const transport = createMockTransport();
		await transport.commands.storyAppendEventV1({ storyId: "story-root", channel: "scene", kind: "user", actorId: "person-me", audienceIds: ["person-me"], body: "비가 *그쳤다*. 그래. 우산을 접었다. 그래." });
		history.replaceState(null, "", "#/story/story-root");
		Range.prototype.getBoundingClientRect ??= () => new DOMRect();
		render(App, { transport });
		const line = await screen.findByText(/우산을 접었다/);
		const last = [...line.childNodes].find((node): node is Text => node instanceof Text && node.data.includes("접었다"))!;
		const pick = async (from: number, to: number) => {
			window.getSelection()!.setBaseAndExtent(last, from, last, to);
			await fireEvent.pointerUp(document);
			return within(await screen.findByRole("toolbar", { name: "선택한 글", hidden: true }));
		};
		const from = last.data.lastIndexOf("그래");
		await fireEvent.click((await pick(from, from + 2)).getByRole("button", { name: "수정", hidden: true }));
		const field = await screen.findByRole("textbox", { name: "고른 글", hidden: true });
		expect(field).toHaveValue("그래");
		await fireEvent.input(field, { target: { value: "좋아" } });
		await fireEvent.keyDown(field, { key: "Enter", ctrlKey: true });
		const bodies = async () => (await transport.commands.storyTimelinePageV1({ storyId: "story-root" })).events.map(e => e.body);
		await waitFor(async () => expect(await bodies()).toContain("비가 *그쳤다*. 그래. 우산을 접었다. 좋아."));
		expect(screen.queryByRole("textbox", { name: "고른 글", hidden: true })).toBeNull();
	});

	it("통합검색은 비어 있으면 최근 대화를 보이고, 어디를 찾을지 고르고, 화살표와 Enter로 연다", async () => {
		const transport = createMockTransport();
		await transport.commands.storyAddCastMemberV1("story-root", "person-yuna");
		await transport.commands.storyCreateV1({ title: "가을 편지", personaId: null, clockDriver: "manual", initialClockAtMs: "0", metaJson: JSON.stringify({ folder: "겨울" }) });
		render(App, { transport });
		await story();
		await fireEvent.click(screen.getByRole("button", { name: "통합검색" }));
		const ask = within(await screen.findByRole("dialog", { name: "통합검색" }));
		expect(ask.queryByRole("heading")).toBeNull();
		expect(ask.queryByRole("button", { name: "닫기" })).toBeNull();
		const quick = ask.getByRole("list", { name: "빠른 이동" });
		const faces = ask.getByRole("list", { name: "최근 캐릭터" });
		const recentList = ask.getByRole("list", { name: "최근 대화" });
		expect(ask.getByText("빠른 이동")).toBeInTheDocument();
		expect(ask.getByText("최근 캐릭터")).toBeInTheDocument();
		expect(ask.getByText("최근 대화")).toBeInTheDocument();
		expect(within(quick).getAllByRole("button").map(b => b.textContent?.trim())).toEqual(["홈", "대화", "캐릭터", "페르소나", "월드인포", "폰", "라이브러리", "설정"]);
		expect(quick.compareDocumentPosition(faces) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy();
		expect(within(faces).getAllByRole("button").map(b => b.title)).toEqual(["Yuna"]);
		expect(faces.compareDocumentPosition(recentList) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy();
		const recent = within(recentList);
		expect(recent.getAllByRole("button").map(b => b.querySelector("b")!.textContent)).toEqual(["가을 편지", "Bookstore Saturday"]);
		expect(recent.getByRole("button", { name: /^가을 편지/ })).toHaveTextContent("겨울");
		const look = async (from: string, to: string) => {
			await fireEvent.click(ask.getByRole("button", { name: `검색 범위: ${from}` }));
			await fireEvent.click(ask.getByRole("menuitemradio", { name: to }));
		};
		const field = ask.getByRole("searchbox");
		await look("전체", "캐릭터");
		await fireEvent.input(field, { target: { value: "yun" } });
		expect(ask.getAllByRole("listitem").map(li => li.textContent?.trim())).toEqual(["Yuna"]);
		await look("캐릭터", "설정");
		await fireEvent.input(field, { target: { value: "정규식" } });
		expect(ask.getAllByRole("listitem").map(li => li.textContent?.trim())).toEqual(["정규식"]);
		await look("설정", "대화");
		await fireEvent.input(field, { target: { value: "" } });
		await fireEvent.keyDown(field, { key: "ArrowDown" });
		await fireEvent.keyDown(field, { key: "Enter" });
		expect(await screen.findByRole("heading", { level: 1, name: "Bookstore Saturday" })).toBeInTheDocument();
		expect(screen.queryByRole("dialog")).toBeNull();
		await fireEvent.click(screen.getByRole("button", { name: "통합검색" }));
		await fireEvent.click(within(await screen.findByRole("list", { name: "최근 캐릭터" })).getByRole("button", { name: "Yuna" }));
		expect(location.hash).toBe("#/characters/person-yuna");
		expect(screen.queryByRole("dialog")).toBeNull();
		await fireEvent.click(screen.getByRole("button", { name: "통합검색" }));
		await fireEvent.click(within(await screen.findByRole("list", { name: "빠른 이동" })).getByRole("button", { name: "홈" }));
		expect(location.hash).toBe("#/");
		expect(screen.queryByRole("dialog")).toBeNull();
	});

	it("그림체를 예시 그림과 함께 모아 두고, 고르면 그 글로 그린다. 문서 목록에는 섞이지 않는다", async () => {
		URL.createObjectURL ??= () => "blob:picture";
		const transport = createMockTransport();
		const { media } = await transport.commands.appSettingsGetV1();
		await transport.commands.appSettingsSetV1({ media: { ...media, imageStyle: "watercolor, soft light", imageNegative: "text" } });
		history.replaceState(null, "", "#/settings/chat");
		render(App, { transport });
		const drawn = async () => (({ imageStyle, imageNegative }) => [imageStyle, imageNegative])((await transport.commands.appSettingsGetV1()).media);
		const press = async (name: string | RegExp) => fireEvent.click(await screen.findByRole("button", { name }));
		const type = async (name: string, value: string) => fireEvent.input(await screen.findByRole("textbox", { name }), { target: { value } });
		expect(await screen.findByRole("button", { name: "그림체: 직접 입력한 그림체" })).toBeInTheDocument();
		await press("그림체 관리");
		await press("새 그림체");
		expect(await screen.findByRole("textbox", { name: "그림체" })).toHaveValue("watercolor, soft light");
		await type("이름", "수채");
		await type("그림체", "watercolor");
		await waitFor(async () => expect(await drawn()).toEqual(["watercolor", "text"]), { timeout: 2000 });
		vi.stubGlobal("createImageBitmap", async () => ({ width: 1, height: 1, close: () => {} }));
		vi.spyOn(HTMLCanvasElement.prototype, "getContext").mockReturnValue({ drawImage: () => {} } as never);
		let n = 0;
		vi.spyOn(HTMLCanvasElement.prototype, "toBlob").mockImplementation(done => done(new Blob([`picture ${n++}`], { type: "image/webp" })));
		vi.spyOn(HTMLInputElement.prototype, "click").mockImplementationOnce(function (this: HTMLInputElement) {
			Object.defineProperty(this, "files", { value: [new File(["a"], "a.png"), new File(["b"], "b.png")] });
			this.dispatchEvent(new Event("change"));
		});
		await press("예시 그림 추가");
		await waitFor(() => expect(within(screen.getByRole("list", { name: "예시 그림" })).getAllByRole("listitem")).toHaveLength(2));
		// The viewer closes alone: the page of the style stays open in the settings.
		await fireEvent.click(screen.getAllByRole("button", { name: /크게 보기$/ })[0]);
		await fireEvent.keyDown(await screen.findByRole("button", { name: "확대" }), { key: "Escape" });
		await waitFor(() => expect(screen.queryByRole("button", { name: "확대" })).toBeNull());
		expect(screen.getByRole("list", { name: "예시 그림" })).toBeInTheDocument();
		await press("뒤로");
		await fireEvent.click(await within(await screen.findByRole("list", { name: "그림체" })).findByRole("button", { name: /^수채 *사용 중/ }));
		await press("뒤로");
		await screen.findByRole("list", { name: "그림체" });
		await press("뒤로");
		await screen.findByRole("heading", { level: 2, name: "대화" });
		await press("그림체: 수채");
		await fireEvent.click(await screen.findByRole("option", { name: "그림체 없음" }));
		await waitFor(async () => expect(await drawn()).toEqual(["", ""]));
		const [kept] = (await transport.commands.libraryListV1("document", false)).filter(i => i.name === "수채");
		expect(JSON.parse(kept.dataJson)).toMatchObject({ text: "watercolor", imageStyle: { negative: "text" } });
		location.hash = "#/library";
		await fireEvent.click(await screen.findByRole("tab", { name: "문서" }));
		expect(screen.queryByText("수채")).toBeNull();
		vi.unstubAllGlobals();
	});

	it("편의 기능은 공급자를 고르면 켜지고, 사용 안 함을 고르면 꺼진다", async () => {
		const transport = createMockTransport();
		history.replaceState(null, "", "#/settings/chat");
		render(App, { transport });
		const saved = async () => (await transport.commands.appSettingsGetV1()).media.translation;
		await fireEvent.click(await screen.findByRole("button", { name: "번역: 사용 안 함" }));
		const providers = within(await screen.findByRole("listbox", { name: "번역" }));
		await fireEvent.click(providers.getByRole("option", { name: /Deterministic Fake/ }));
		await waitFor(async () => expect((await saved()).enabled).toBe(true));
		expect((await saved()).profileId).toBe("prof-fake-default");
		await fireEvent.click(await screen.findByRole("button", { name: "번역 모델: 공급자 기본 (fake-v1)" }));
		await fireEvent.click(await screen.findByRole("option", { name: /^fake-v1/ }));
		await waitFor(async () => expect((await saved()).model).toBe("fake-v1"));
		expect(screen.queryByRole("textbox", { name: "번역 모델" })).toBeNull();
		await fireEvent.click(screen.getByRole("button", { name: /^번역: / }));
		await fireEvent.click(within(await screen.findByRole("listbox", { name: "번역" })).getByRole("option", { name: "사용 안 함" }));
		await waitFor(async () => expect((await saved()).enabled).toBe(false));
		expect(screen.queryByRole("button", { name: /^번역 모델: / })).toBeNull();
	});

	it("상태창은 윗줄, 스티커, 인라인 가운데 고른 곳에 보이고, 끄면 어디에도 없다", async () => {
		for (const [place, buttons, inline] of [["top", 1, false], ["sticker", 1, false], ["inline", 0, true], ["none", 0, false]] as const) {
			const transport = createMockTransport();
			await transport.commands.storyVariablesSetV1("story-root", [{ key: "호감도", valueJson: "30" }], "scene", null, "1", "1");
			history.replaceState(null, "", "#/settings/status");
			render(App, { transport });
			await fireEvent.change(await screen.findByRole("combobox", { name: "표시 방식" }), { target: { value: place } });
			await waitFor(async () => expect((await transport.commands.appSettingsGetV1()).statusPlace).toBe(place));
			location.hash = "#/story/story-root";
			const main = within(screen.getByRole("main"));
			await main.findByRole("heading", { level: 1, name: "Bookstore Saturday" });
			await main.findByText(/meet at the bookstore/);
			await waitFor(() => expect(main.queryAllByRole("button", { name: "상태창 보기" })).toHaveLength(buttons));
			if (inline) expect(await main.findByRole("group", { name: "상태창" })).toHaveTextContent("호감도");
			else expect(main.queryByRole("group", { name: "상태창" })).toBeNull();
			cleanup();
		}
	});

	it("알림 위치를 고르면 그 자리에 알림이 하나 떠서 보여 준다", async () => {
		const transport = createMockTransport();
		history.replaceState(null, "", "#/settings/theme");
		render(App, { transport });
		await fireEvent.change(await screen.findByRole("combobox", { name: "알림 위치" }), { target: { value: "top_right" } });
		const shown = await screen.findByText("알림이 여기에 표시됩니다.");
		expect(shown.closest("[data-place]")).toHaveAttribute("data-place", "top_right");
		expect((await transport.commands.appSettingsGetV1()).noticePlace).toBe("top_right");
	});

	describe("오른쪽 칸", () => {
		async function open(prepare?: (commands: ReturnType<typeof createMockTransport>["commands"]) => Promise<unknown>) {
			history.replaceState(null, "", "#/story/story-root");
			const transport = createMockTransport();
			await transport.commands.storyAddCastMemberV1("story-root", "person-yuna");
			await prepare?.(transport.commands);
			render(App, { transport });
			await nav();
			const side = within(await screen.findByRole("complementary", { name: "이야기 정보" }));
			const meta = async () => JSON.parse((await transport.commands.storyListV1(false)).find(s => s.id === "story-root")!.metaJson);
			return { transport, side, meta };
		}

		it("메모와 작가 노트를 적으면 이야기에 남고, 비우면 없어진다", async () => {
			const { side, meta } = await open();
			const write = async (name: string, value: string) => {
				const field = side.getByRole("textbox", { name });
				await fireEvent.input(field, { target: { value } });
				await fireEvent.blur(field);
			};
			await write("메모", "생일은 3월");
			await waitFor(async () => expect(await meta()).toMatchObject({ memo: "생일은 3월" }));
			await write("작가 노트", "묘사는 짧게");
			await waitFor(async () => expect(await meta()).toMatchObject({ memo: "생일은 3월", authorNote: { text: "묘사는 짧게", depth: 4 } }));
			await write("작가 노트", "");
			await waitFor(async () => expect(await meta()).not.toHaveProperty("authorNote"));
		});

		it("칸을 벗어나지 않고 바로 다른 탭으로 가도 메모가 남는다", async () => {
			const { side, meta } = await open();
			await fireEvent.input(side.getByRole("textbox", { name: "메모" }), { target: { value: "우산" } });
			await fireEvent.click(side.getByRole("tab", { name: "컨텍스트" }));
			await waitFor(async () => expect(await meta()).toMatchObject({ memo: "우산" }), { timeout: 400 });
		});

		it("로어북을 이 이야기에 넣고 뺀다", async () => {
			const { transport, side } = await open(c => c.libraryUpsertV1({ kind: "lorebook", name: "항구 마을", scope: "global", enabled: true, sortOrder: 0, dataJson: '{"entries":[]}' }));
			const books = async () => (await transport.commands.storyGetLibraryBindingV1("story-root")).lorebookIds.length;
			const before = await books();
			await fireEvent.click(side.getByRole("button", { name: "이 이야기 전용에 추가" }));
			await fireEvent.click(await side.findByRole("menuitem", { name: "항구 마을" }));
			await fireEvent.click(await side.findByRole("button", { name: "항구 마을 제거" }));
			await waitFor(async () => expect(await books()).toBe(before));
			expect(side.queryByRole("button", { name: "항구 마을 제거" })).toBeNull();
		});

		it("서술 방식을 고르면 답을 쓰는 이와 아는 범위가 바뀐다", async () => {
			const { transport, side } = await open();
			const start = vi.spyOn(transport.commands, "generateStartV1");
			const main = within(screen.getByRole("main"));
			const send = async () => {
				const before = start.mock.calls.length;
				await waitFor(() => expect(main.getByRole("button", { name: "이어 가기" })).toBeInTheDocument());
				await fireEvent.click(main.getByRole("button", { name: "이어 가기" }));
				await waitFor(() => expect(start).toHaveBeenCalledTimes(before + 1));
				return start.mock.lastCall![0];
			};
			expect((await send()).narrator).toBeNull();
			await fireEvent.click(side.getByRole("button", { name: "스토리 설정" }));
			await fireEvent.click(side.getByRole("button", { name: "서술 시점: 등장인물이 직접 응답" }));
			await fireEvent.click(side.getByRole("option", { name: /3인칭 제한 시점/ }));
			await fireEvent.click(await side.findByRole("button", { name: "시점 인물: Me" }));
			await fireEvent.click(side.getByRole("option", { name: /Yuna/ }));
			await side.findByRole("button", { name: "시점 인물: Yuna" });
			expect((await send()).narrator).toEqual({ view: "limited", focusId: "person-yuna" });
			await fireEvent.click(side.getByRole("button", { name: /^서술 시점:/ }));
			await fireEvent.click(side.getByRole("option", { name: /전지적/ }));
			await waitFor(() => expect(side.queryByRole("button", { name: /^시점 인물/ })).toBeNull());
			expect((await send()).narrator).toEqual({ view: "omniscient", focusId: null });
		});

		it("등장인물을 더할 때 지금까지의 이야기를 알게 할 수 있다", async () => {
			const { transport, side } = await open();
			const append = vi.spyOn(transport.commands, "storyAppendEventV1");
			await fireEvent.click(side.getByRole("button", { name: "스토리 설정" }));
			await fireEvent.click(side.getByRole("button", { name: "등장인물 추가" }));
			const dialog = within(screen.getByRole("dialog", { name: "등장인물 추가" }));
			await fireEvent.click(dialog.getByRole("switch", { name: "지금까지의 이야기를 알고 있음" }));
			await fireEvent.click(dialog.getByRole("button", { name: /Minji/ }));
			expect(await within(screen.getByRole("main")).findByText("Minji · 지금까지의 이야기를 알게 됨")).toBeInTheDocument();
			expect(append.mock.calls[0][0]).toMatchObject({ kind: "caught_up", actorId: "person-minji", channel: "scene" });
			expect(JSON.parse(append.mock.calls[0][0].metaJson!)).toEqual({ from: "person-me" });
		});

		it("시각을 바꾸면 이야기의 시계가 바뀐다", async () => {
			const { transport, side } = await open();
			await fireEvent.click(side.getByRole("button", { name: "스토리 설정" }));
			await fireEvent.click(side.getByRole("button", { name: "시각 변경" }));
			const dialog = within(screen.getByRole("dialog", { name: "시각 변경" }));
			await fireEvent.input(dialog.getByLabelText("시각"), { target: { value: "1999-12-31T23:50" } });
			await fireEvent.click(dialog.getByRole("button", { name: "저장" }));
			expect(await side.findByText(/1999년 12월 31일/)).toBeInTheDocument();
			const { clock } = (await transport.commands.storyListV1(false)).find(s => s.id === "story-root")!;
			expect(Number(clock.effectiveClockAtMs)).toBe(new Date("1999-12-31T23:50").getTime());
		});

		it("캐시가 왜 그런지 점에 대면 보이고, 최근 응답 캐시는 눌러야 열린다", async () => {
			const { side } = await open();
			await fireEvent.click(side.getByRole("tab", { name: "컨텍스트" }));
			const dot = await side.findByRole("button", { name: /^캐시 상태/ });
			await fireEvent.click(dot);
			expect(side.getByRole("tooltip").querySelectorAll("p").length).toBeGreaterThan(0);
			await fireEvent.click(dot);
			expect(side.queryByRole("tooltip")).toBeNull();
			const recent = side.getByText("최근 응답 캐시").closest("details")!;
			expect(recent).not.toHaveAttribute("open");
			await fireEvent.click(side.getByText("최근 응답 캐시"));
			expect(recent).toHaveAttribute("open");
			expect(side.getByText(/^직전 응답: 입력/)).toBeInTheDocument();
		});

		it("정규식을 더하고, 끄고, 순서를 바꾸고, 지운다", async () => {
			const { transport, side } = await open();
			const mine = async () => (await transport.commands.libraryListV1("regex", false)).filter(i => i.scopeId === "person-yuna").flatMap(i => JSON.parse(i.dataJson));
			for (const name of ["생각 지우기", "별표 지우기"]) {
				await fireEvent.click(side.getByRole("button", { name: "Yuna 정규식 추가" }));
				const dialog = within(screen.getByRole("dialog"));
				await fireEvent.input(dialog.getByRole("textbox", { name: "이름" }), { target: { value: name } });
				await fireEvent.input(dialog.getByRole("textbox", { name: "찾을 패턴" }), { target: { value: "/x/g" } });
				await fireEvent.click(dialog.getByRole("button", { name: "저장" }));
				await side.findByRole("button", { name: `${name} 편집` });
			}
			await fireEvent.click(side.getByRole("switch", { name: "생각 지우기 사용" }));
			await waitFor(async () => expect((await mine()).map(s => s.disabled)).toEqual([true, false]));
			await fireEvent.keyDown(side.getByRole("button", { name: "별표 지우기 끌어서 순서 바꾸기" }), { key: "ArrowUp" });
			await waitFor(async () => expect((await mine()).map(s => s.scriptName)).toEqual(["별표 지우기", "생각 지우기"]));
			await fireEvent.click(side.getByRole("button", { name: "생각 지우기 삭제" }));
			await waitFor(async () => expect((await mine()).map(s => s.scriptName)).toEqual(["별표 지우기"]));
		});

		it("프리셋 전용 정규식은 개요에서 전역 규칙과 따로 표시되고 선택을 해제하면 사라진다", async () => {
			const { transport, side } = await open(async commands => {
				vi.spyOn(commands, "storyTimelinePageV1");
				const script = { scriptName: "항상 치환", findRegex: "x", placement: [2] };
				const common = { scope: "global" as const, enabled: true, sortOrder: 0 };
				await commands.libraryUpsertV1({ ...common, kind: "regex", name: "전역", dataJson: JSON.stringify([script]) });
				const preset = await commands.libraryUpsertV1({ ...common, kind: "preset", name: "테스트", dataJson: JSON.stringify({ prompts: [], regexEnabled: true, regexScripts: [{ ...script, scriptName: "선택 시 치환" }] }) });
				await commands.storyBindLibraryV1({ storyId: "story-root", presetId: preset.id, lorebookIds: [] });
			});
			expect(await side.findByText("선택 시 치환")).toBeInTheDocument();
			await within(screen.getByRole("main")).findByText(/meet at the bookstore/);
			// Loading the initial binding must not interrupt a read in progress.
			expect(vi.mocked(transport.commands.storyTimelinePageV1).mock.calls.filter(([page]) => page.limit === 50 && !page.beforeSeq)).toHaveLength(1);
			const redraw = vi.spyOn(transport.commands, "storyRenderEntriesV1");
			await fireEvent.click(side.getByRole("button", { name: "프리셋: 테스트" }));
			await fireEvent.click(side.getByRole("option", { name: "앱 기본값" }));
			await waitFor(() => expect(side.queryByText("선택 시 치환")).toBeNull());
			expect(side.getByText("항상 치환")).toBeInTheDocument();
			await waitFor(() => expect(redraw).toHaveBeenCalledWith(expect.objectContaining({ storyId: "story-root", streaming: false })));
		}, 15000);

		it.each([undefined, false])("이전 프리셋의 정규식이 별도 설정 없이 개요에 표시된다 (%s)", async regexEnabled => {
			const { side } = await open(async commands => {
				const dataJson = JSON.stringify({ prompts: [], regexEnabled, regexScripts: [{ scriptName: "이전 규칙", findRegex: "우편함", placement: [2] }] });
				const legacy = await commands.libraryUpsertV1({ kind: "preset", name: "이전 프리셋", scope: "global", enabled: true, sortOrder: 0, dataJson });
				await commands.storyBindLibraryV1({ storyId: "story-root", presetId: legacy.id, lorebookIds: [] });
			});
			await side.findByRole("button", { name: "프리셋: 이전 프리셋" });
			expect(await side.findByText("이전 규칙")).toBeInTheDocument();
			await fireEvent.click(side.getByRole("tab", { name: "컨텍스트" }));
			await side.findByRole("switch", { name: "이전 규칙 사용" });
			expect(side.queryByRole("switch", { name: "프리셋 정규식 사용" })).toBeNull();
		}, 15000);

		it("프리셋 전용 정규식은 프리셋을 따라가고 마지막 규칙을 삭제해도 프리셋은 남는다", async () => {
			const { transport, side } = await open();
			const list = () => transport.commands.libraryListV1("regex", false);
			const separate = await list();
			const saved = async () => JSON.parse((await transport.commands.libraryListV1("preset", false)).find(i => i.id === "lib-preset-default")!.dataJson);
			await fireEvent.click(side.getByRole("tab", { name: "컨텍스트" }));
			await fireEvent.click(await side.findByRole("button", { name: "새 정규식" }));
			const dialog = within(screen.getByRole("dialog"));
			await fireEvent.input(dialog.getByRole("textbox", { name: "이름" }), { target: { value: "전용 치환" } });
			await fireEvent.input(dialog.getByRole("textbox", { name: "찾을 패턴" }), { target: { value: "/test/g" } });
			await fireEvent.click(dialog.getByRole("button", { name: "저장" }));
			await fireEvent.click(await side.findByRole("switch", { name: "전용 치환 사용" }));
			await fireEvent.click(side.getByRole("button", { name: /^프리셋: Sandcastle/ }));
			await fireEvent.click(side.getByRole("option", { name: "앱 기본값" }));
			await waitFor(async () => expect(await saved()).toMatchObject({ regexEnabled: true, regexScripts: [{ scriptName: "전용 치환", disabled: true }], temperature: 0.7 }));
			expect(side.queryByText("전용 치환")).toBeNull();
			await fireEvent.click(side.getByRole("button", { name: "프리셋: 앱 기본값" }));
			await fireEvent.click(side.getByRole("option", { name: /^Sandcastle/ }));
			await fireEvent.click(await side.findByRole("button", { name: "전용 치환 삭제" }));
			await waitFor(async () => expect((await saved()).regexScripts).toEqual([]), { timeout: 2000 });
			expect(await list()).toEqual(separate);
		}, 15000);

		it("컨텍스트에서 토큰과 비용을 보고, 새 프리셋의 블록을 고치면 저절로 저장된다", async () => {
			const { transport, side } = await open();
			const start = vi.spyOn(transport.commands, "generateStartV1");
			await fireEvent.click(side.getByRole("tab", { name: "컨텍스트" }));
			expect(await side.findByText(/^설정·캐릭터 [\d,]+$/)).toBeInTheDocument();
			expect(side.getByText("예상 비용")).toBeInTheDocument();
			await fireEvent.click(await side.findByRole("button", { name: /^프리셋: Sandcastle/ }));
			await fireEvent.click(side.getByRole("option", { name: "앱 기본값" }));
			await fireEvent.click(await side.findByRole("button", { name: "새 프리셋" }));
			await fireEvent.click(await side.findByRole("button", { name: "기본 프롬프트" }));
			await fireEvent.input(side.getByRole("textbox", { name: "내용" }), { target: { value: "한국어로 쓴다." } });
			await waitFor(
				async () => {
					const { presetId } = await transport.commands.storyGetLibraryBindingV1("story-root");
					const saved = (await transport.commands.libraryListV1("preset", false)).find(i => i.id === presetId)!;
					expect(JSON.parse(saved.dataJson)).toMatchObject({ prompts: [{ content: "한국어로 쓴다." }, { marker: true }], promptOrder: ["main", "chatHistory"] });
				},
				{ timeout: 2000 },
			);
			await fireEvent.click(side.getByRole("switch", { name: "재생성 사용" }));
			await fireEvent.input(side.getByRole("textbox", { name: "챕터 요약", hidden: true }), { target: { value: "세 문장으로." } });
			await waitFor(
				async () => {
					const { presetId } = await transport.commands.storyGetLibraryBindingV1("story-root");
					const saved = (await transport.commands.libraryListV1("preset", false)).find(i => i.id === presetId)!;
					expect(JSON.parse(saved.dataJson).utilityPrompts).toEqual({ regenerateReply: { on: false }, chapterSummary: { text: "세 문장으로." } });
				},
				{ timeout: 2000 },
			);
			expect(start).not.toHaveBeenCalled();
		});

		it("이야기를 글로 내보낸다", async () => {
			const saved: [string, string, string][] = [];
			window.SandcastleFiles = { save: (...file) => void saved.push(file) };
			const { side } = await open();
			await fireEvent.click(side.getByRole("button", { name: "내보낼 형식" }));
			await fireEvent.click(side.getByRole("menuitemradio", { name: "텍스트 (.txt)" }));
			await fireEvent.click(side.getByRole("button", { name: "파일로 내보내기" }));
			await waitFor(() => expect(saved).toHaveLength(1));
			delete window.SandcastleFiles;
			expect(saved[0][0]).toBe("Bookstore Saturday.txt");
			const text = new TextDecoder().decode(Uint8Array.from(atob(saved[0][2]), c => c.charCodeAt(0)));
			expect(text).toContain("Me: Let's meet at the bookstore at 3pm.");
		});
	});

	describe("오른쪽 칸의 나머지 탭", () => {
		async function open(tab: string, prepare?: (commands: ReturnType<typeof createMockTransport>["commands"]) => Promise<unknown>) {
			history.replaceState(null, "", "#/story/story-root");
			const transport = createMockTransport();
			for (const person of ["person-yuna", "person-minji"]) await transport.commands.storyAddCastMemberV1("story-root", person);
			await prepare?.(transport.commands);
			render(App, { transport });
			await nav();
			const side = within(await screen.findByRole("complementary", { name: "이야기 정보" }));
			await fireEvent.click(side.getByRole("tab", { name: tab }));
			const main = within(screen.getByRole("main"));
			const press = async (name: string | RegExp, where: Pick<typeof side, "findByRole"> = side) => fireEvent.click(await where.findByRole("button", { name }));
			const pick = async (menu: string, item: string) => {
				await press(menu);
				await fireEvent.click(await waitFor(() => side.queryByRole("menuitem", { name: item }) ?? side.getByRole("menuitemradio", { name: item })));
			};
			const dialog = async (name: string) => within(await screen.findByRole("dialog", { name }));
			const type = (where: ReturnType<typeof within>, name: string, value: string) => fireEvent.input(where.getByRole("textbox", { name }), { target: { value } });
			const meta = async () => JSON.parse((await transport.commands.storyListV1(false)).find(s => s.id === "story-root")!.metaJson);
			return { transport, side, main, press, pick, dialog, type, meta };
		}

		it("챕터는 본문에 번호와 제목으로 서고, 앞 챕터의 요약을 적고 끈다", async () => {
			const { main, side, press, pick, type, meta } = await open("목차", c => c.chapterSplitV1({ storyId: "story-root", afterSeq: "1", title: "비 갠 뒤", audienceIds: ["person-me"] }));
			expect(await main.findByRole("heading", { level: 2, name: "비 갠 뒤" })).toBeInTheDocument();
			expect(main.getByText("1화")).toBeInTheDocument();
			expect(main.getByText("2화")).toBeInTheDocument();
			expect(main.getByText("2화").parentElement).toHaveTextContent(/\d+월 \d+일/);
			expect(main.getByText("2화").closest(".chapter")!.querySelector("img")).toBeNull();
			expect(side.queryByRole("button", { name: /새 챕터/ })).toBeNull();
			await press(/· 시작/);
			expect(await within(side.getByRole("region", { name: "시작" })).findByRole("listitem")).toHaveTextContent(/^#1Let's meet/);
			expect(side.queryByText(/요약/)).toBeNull();
			await fireEvent.input(side.getByRole("searchbox", { name: "목차에서 검색" }), { target: { value: "없는 말" } });
			expect(await side.findByText("검색 결과가 없습니다.")).toBeInTheDocument();
			await fireEvent.input(side.getByRole("searchbox", { name: "목차에서 검색" }), { target: { value: "" } });
			await pick("모아 보기", "모두 접기");
			expect(side.queryByRole("listitem")).toBeNull();
			await fireEvent.click(side.getByRole("tab", { name: "기억" }));
			const first = within(await side.findByRole("article", { name: "시작" }));
			await press(/시작/, first);
			await press("AI로 요약하기", first);
			await waitFor(() => expect(side.getByRole("textbox", { name: "요약" })).toHaveValue("둘은 서점에서 만나기로 했다."));
			await type(side as never, "요약", "서점에서 만나기로 했다.");
			await press("저장");
			await waitFor(async () => expect((await meta()).chapters.summaries["0"]).toEqual({ text: "서점에서 만나기로 했다.", off: false }));
			await fireEvent.click(await side.findByRole("switch", { name: "시작 요약 사용" }));
			await waitFor(async () => expect((await meta()).chapters.summaries["0"].off).toBe(true));
			await fireEvent.contextMenu(main.getByRole("heading", { level: 2, name: "비 갠 뒤" }));
			await fireEvent.click(await main.findByRole("menuitem", { name: "챕터 구분 삭제" }));
			await waitFor(() => expect(main.queryByRole("heading", { level: 2, name: "비 갠 뒤" })).toBeNull());
		});

		it("목차에서 오른쪽 버튼을 누르면 챕터의 제목과 그림, 줄에 보일 글을 바꾼다", async () => {
			const { transport, side, main, dialog, type, meta } = await open("목차");
			vi.spyOn(transport.commands, "blobPutV1").mockResolvedValue({ sha256: "e".repeat(64) } as never);
			vi.stubGlobal("createImageBitmap", async () => ({ width: 1, height: 1, close: () => {} }));
			vi.spyOn(HTMLCanvasElement.prototype, "getContext").mockReturnValue({ drawImage: () => {} } as never);
			vi.spyOn(HTMLCanvasElement.prototype, "toBlob").mockImplementation(done => done(new Blob(["picture"], { type: "image/webp" })));
			vi.spyOn(HTMLInputElement.prototype, "click").mockImplementationOnce(function (this: HTMLInputElement) {
				Object.defineProperty(this, "files", { value: [new File(["a"], "a.png", { type: "image/png" })] });
				this.dispatchEvent(new Event("change"));
			});
			const choose = async (on: HTMLElement, name: string) => {
				await fireEvent.contextMenu(on);
				await fireEvent.click(await side.findByRole("menuitem", { name }));
			};
			const chapter = await side.findByRole("button", { name: /시작$/ });
			await choose(chapter, "제목 바꾸기");
			await type(await dialog("제목 바꾸기"), "제목", "첫 만남");
			await fireEvent.click((await dialog("제목 바꾸기")).getByRole("button", { name: "저장" }));
			expect(await main.findByRole("heading", { level: 2, name: "첫 만남" })).toBeInTheDocument();
			await choose(await side.findByRole("button", { name: /첫 만남$/ }), "이미지 추가…");
			await waitFor(async () => expect((await meta()).chapters).toMatchObject({ opening: "첫 만남", banners: { "0": "e".repeat(64) } }));
			expect(vi.mocked(transport.commands.blobPutV1).mock.lastCall![0]).toMatchObject({ mimeType: "image/webp" });
			// One that moves keeps moving.
			vi.mocked(HTMLInputElement.prototype.click).mockImplementationOnce(function (this: HTMLInputElement) {
				Object.defineProperty(this, "files", { value: [new File(["GIF89a"], "a.gif", { type: "image/gif" })] });
				this.dispatchEvent(new Event("change"));
			});
			await choose(await side.findByRole("button", { name: /첫 만남$/ }), "이미지 바꾸기…");
			await waitFor(() => expect(vi.mocked(transport.commands.blobPutV1).mock.lastCall![0]).toMatchObject({ mimeType: "image/gif", dataB64: btoa("GIF89a") }));
			const row = () => within(side.getByRole("region", { name: "첫 만남" })).getAllByRole("listitem")[0].querySelector<HTMLElement>("button")!;
			await waitFor(() => expect(row()).toHaveTextContent(/Let's meet/));
			await choose(row(), "목차 글 바꾸기");
			await type(await dialog("목차 글 바꾸기"), "목차에 보일 글", "서점 약속");
			await fireEvent.click((await dialog("목차 글 바꾸기")).getByRole("button", { name: "저장" }));
			await waitFor(() => expect(row()).toHaveTextContent("#1서점 약속"));
			expect(main.getByText(/meet at the bookstore/)).toBeInTheDocument();
			await choose(row(), "원래 글로 되돌리기");
			await waitFor(() => expect(row()).toHaveTextContent(/Let's meet/));
			expect((await meta()).chapters.opening).toBe("첫 만남");
			vi.unstubAllGlobals();
		});

		it("탭 아이콘을 끌어 순서를 바꾸면 다시 열어도 그대로고, 끈 탭이 골라지지는 않는다", async () => {
			const { transport, side } = await open("목차");
			const names = (where = side) => where.getAllByRole("tab").map(tab => tab.getAttribute("aria-label"));
			vi.spyOn(HTMLElement.prototype, "getBoundingClientRect").mockImplementation(function (this: HTMLElement) {
				return new DOMRect([...(this.parentElement?.children ?? [])].indexOf(this) * 30, 0, 30, 30);
			});
			const phone = side.getByRole("tab", { name: "폰" });
			await fireEvent.pointerDown(phone, { button: 0, clientX: 165 });
			await fireEvent.pointerMove(window, { clientX: 5 });
			await fireEvent.pointerUp(window);
			await fireEvent.click(phone);
			vi.restoreAllMocks();
			expect(names().slice(0, 4)).toEqual(["폰", "개요", "컨텍스트", "목차"]);
			expect(side.getByRole("tab", { name: "목차" })).toHaveAttribute("aria-selected", "true");
			await fireEvent.keyDown(side.getByRole("tab", { name: "목차" }), { key: "ArrowLeft", shiftKey: true });
			cleanup();
			render(App, { transport });
			const again = within(await screen.findByRole("complementary", { name: "이야기 정보" }));
			expect(names(again).slice(0, 4)).toEqual(["폰", "개요", "목차", "컨텍스트"]);
		});

		it("폰에서는 닫기 버튼으로 본문에 돌아온다", async () => {
			setNarrow(true);
			history.replaceState(null, "", "#/story/story-root");
			render(App, { transport: createMockTransport() });
			await fireEvent.click(await screen.findByRole("button", { name: "오른쪽 사이드바 열기" }));
			const side = within(await screen.findByRole("complementary", { name: "이야기 정보" }));
			await fireEvent.click(side.getByRole("button", { name: "닫기" }));
			await waitFor(() => expect(screen.queryByRole("complementary", { name: "이야기 정보" })).toBeNull());
		});

		it("챕터마다 그대로 보낼 메시지 수는 설정에서 정한다", async () => {
			const transport = createMockTransport();
			history.replaceState(null, "", "#/settings/chat");
			render(App, { transport });
			await fireEvent.click(await screen.findByRole("button", { name: "늘리기" }));
			await waitFor(async () => expect((await transport.commands.appSettingsGetV1()).chapterRecent).toBe(9));
		});

		it("자동 기억 정리를 켜고 미정리 메시지 기준을 바꿀 수 있다", async () => {
			const transport = createMockTransport();
			history.replaceState(null, "", "#/settings/chat");
			render(App, { transport });
			const initial = await transport.commands.appSettingsGetV1();
			expect(initial.memoryAutoExtract).toBe(false);
			expect(initial.memoryExtractEvery).toBe(30);

			const toggle = await screen.findByRole("switch", { name: "자동 기억 정리" });
			expect(toggle).not.toBeChecked();
			expect(screen.queryByRole("spinbutton", { name: "자동 정리 기준 메시지 수" })).toBeNull();

			await fireEvent.click(toggle);
			await waitFor(async () => expect((await transport.commands.appSettingsGetV1()).memoryAutoExtract).toBe(true));

			const count = await screen.findByRole("spinbutton", { name: "자동 정리 기준 메시지 수" });
			expect(count).toHaveValue(30);
			await fireEvent.input(count, { target: { value: "20" } });
			await fireEvent.change(count);
			await waitFor(async () => expect((await transport.commands.appSettingsGetV1()).memoryExtractEvery).toBe(20));

			await fireEvent.click(screen.getByRole("switch", { name: "자동 기억 정리" }));
			await waitFor(async () => expect((await transport.commands.appSettingsGetV1()).memoryAutoExtract).toBe(false));
			expect(screen.queryByRole("spinbutton", { name: "자동 정리 기준 메시지 수" })).toBeNull();
		});

		it("기억 보조 모델을 고르면 기억 정리도 그 모델이 하고, 다시 끌 수 있다", async () => {
			const transport = createMockTransport();
			const small = await transport.commands.providerUpsertProfileV1({ name: "작은 공급자", providerKind: "fake", baseUrl: null, defaultModel: "small-1", maxContextTokens: 32000, maxOutputTokens: 1000, enabled: true });
			history.replaceState(null, "", "#/settings/chat");
			render(App, { transport });
			const saved = async () => (await transport.commands.appSettingsGetV1()).memoryModel;
			await transport.commands.appSettingsSetV1({ memoryModel: { profileId: "", model: "" } });
			const choose = async (name: RegExp) => {
				await fireEvent.click(await screen.findByRole("button", { name: /^기억 보조 모델:/ }));
				await fireEvent.click(await screen.findByRole("option", { name }));
			};
			expect(await screen.findByText(/최근 대화가 이 공급자에게도 전송됩니다/)).toBeInTheDocument();
			expect(screen.queryByRole("switch", { name: "자동 기억 정리" })).toBeNull();
			await choose(/작은 공급자/);
			await waitFor(async () => expect(await saved()).toEqual({ profileId: small.id, model: "" }));
			cleanup();

			const start = vi.spyOn(transport.commands, "memoryExtractStartV1");
			history.replaceState(null, "", "#/story/story-root");
			render(App, { transport });
			const side = within(await screen.findByRole("complementary", { name: "이야기 정보" }));
			await fireEvent.click(await side.findByRole("tab", { name: "기억" }));
			await fireEvent.click(await side.findByRole("button", { name: "요약" }));
			await fireEvent.click(within(await screen.findByRole("dialog", { name: "기억 정리" })).getByRole("button", { name: "기억 정리" }));
			await waitFor(() => expect(start).toHaveBeenCalledWith(expect.objectContaining({ profileId: small.id, modelOverride: "small-1" })));
			cleanup();

			history.replaceState(null, "", "#/settings/chat");
			let release!: () => void;
			const originalSet = transport.commands.appSettingsSetV1;
			vi.spyOn(transport.commands, "appSettingsSetV1").mockImplementationOnce(
				patch => new Promise(resolve => (release = () => resolve(originalSet(patch)))),
			);
			render(App, { transport });
			expect(await screen.findByRole("button", { name: "모델: 공급자 기본 (small-1)" })).toBeInTheDocument();
			await choose(/사용 안 함/);
			expect(screen.queryByRole("button", { name: /^모델: / })).toBeNull();
			release();
			await waitFor(async () => expect(await saved()).toBeNull());
		});

		it("분기는 목차에서 갈라진 메시지 아래에 있고, 누르면 그 이야기로, 거기서는 원래 이야기로 간다", async () => {
			const { main, side, pick } = await open("목차", c => c.storyForkV1({ parentStoryId: "story-root", forkSeq: "1", title: "만약 비가 왔다면" }));
			expect(side.queryByRole("tab", { name: "분기" })).toBeNull();
			const way = await side.findByRole("button", { name: /^만약 비가 왔다면/ });
			expect(way.closest("li")).toHaveTextContent(/^#1/);
			await pick("모아 보기", "분기만");
			await waitFor(() => expect(side.getAllByRole("listitem")).toHaveLength(1));
			await fireEvent.click(side.getByRole("button", { name: "분기만, 전체" }));
			await fireEvent.click(await side.findByRole("button", { name: /^만약 비가 왔다면/ }));
			expect(await screen.findByRole("heading", { level: 1, name: "만약 비가 왔다면" })).toBeInTheDocument();
			const again = within(await screen.findByRole("complementary", { name: "이야기 정보" }));
			await fireEvent.click(await again.findByRole("button", { name: /^Bookstore Saturday *원래 이야기$/ }));
			expect(await screen.findByRole("heading", { level: 1, name: "Bookstore Saturday" })).toBeInTheDocument();
			expect(main).toBeDefined();
		});

		it("분기가 없으면 만드는 법을 알려 준다", async () => {
			const { side, pick } = await open("목차", async c => {
				for (const s of await c.storyListV1(false)) if (s.parentId === "story-root") await c.storySoftDeleteV1("story", [s.id], null, null);
			});
			await pick("모아 보기", "분기만");
			expect(await side.findByText(/아직 분기가 없습니다/)).toBeInTheDocument();
		});

		it("지금 읽는 곳을 목차에서 알려 주고, 접혀 있으면 펼쳐서 보여 준다", async () => {
			const { side, press, pick } = await open("목차", async c => {
				await c.storyAppendEventV1({ storyId: "story-root", channel: "scene", kind: "user", actorId: "person-me", audienceIds: ["person-me"], body: "마지막 말" });
			});
			await waitFor(() => expect(side.getByRole("button", { current: "location" })).toHaveTextContent("마지막 말"));
			await pick("모아 보기", "모두 접기");
			expect(side.queryByRole("listitem")).toBeNull();
			await press("지금 읽는 곳으로");
			await waitFor(() => expect(side.getByRole("button", { current: "location" })).toHaveTextContent("마지막 말"));
		});

		it("등장인물의 순서를 바꾸고 뺀다", async () => {
			const { transport, side, press } = await open("등장인물");
			const names = () => within(side.getByRole("list", { name: "등장인물" })).getAllByRole("link").map(a => a.textContent);
			const [first, second] = names();
			await press(`${second} 위로`);
			await waitFor(() => expect(names()).toEqual([second, first]));
			await press(`${second} 제거`);
			await waitFor(() => expect(names()).toEqual([first]));
			expect((await transport.commands.storyListCastV1("story-root")).length).toBe(1);
		});

		it("기억을 아는 이로 거르고, 고치고, 중요하게 두고, 잊게 한다", async () => {
			const { transport, side, press, type } = await open("기억", async c => {
				await c.memoryUpsertBeliefV1({ storyId: "story-root", ownerId: "person-yuna", topicKey: "gift", value: "선물은 책", detail: "", sourceKind: "witnessed", originSeq: "1", isPrivate: false });
			});
			const change = vi.spyOn(transport.commands, "memoryMutateItemV1");
			await press(/^Yuna 선물은 책/);
			expect(await side.findByText(/^모르는 인물: /)).toHaveTextContent("Minji");
			const long = () => within(side.getByRole("list", { name: "기억" }));
			await press("편집", long());
			await type(side as never, "기억 편집", "선물은 우산");
			await press("저장");
			await press(/^Yuna 선물은 우산/);
			await press("중요 표시", long());
			const top = () => long().getAllByRole("listitem").slice(0, 2);
			await waitFor(() => expect(top().map(li => li.textContent).join()).toContain("선물은 우산"));
			await waitFor(() => expect(side.getByRole("button", { name: /^Yuna 선물은 우산.*중요/ })).toBeInTheDocument());
			await fireEvent.click(side.queryByRole("button", { name: "잊게 하기" }) ?? (await side.findByRole("button", { name: /^Yuna 선물은 우산/ })));
			if (side.queryByRole("button", { name: "잊게 하기" })) await press("잊게 하기");
			await waitFor(() => expect(side.queryByText(/선물은 우산/)).toBeNull());
			const view = async (setting: RegExp, choice: string) => {
				await press("보기 옵션");
				await press(setting);
				await fireEvent.click(await side.findByRole("radio", { name: choice }));
				await fireEvent.keyDown(side.getByRole("dialog"), { key: "Escape" });
			};
			await view(/잊은 기억/, "표시");
			await side.findByText(/선물은 우산/);
			expect(change.mock.calls.map(c => c[0].action.action)).toEqual(["edit", "pin", "suppress"]);
			await view(/아는 인물/, "Minji");
			await waitFor(() => expect(side.queryByText(/선물은 우산/)).toBeNull());
		});

		it("기억 보조 모델이 없으면 기억 탭이 비고, 그 자리에서 고르러 간다", async () => {
			const { transport, side, press } = await open("기억", c => c.appSettingsSetV1({ memoryModel: { profileId: "", model: "" } }));
			await side.findByText("기억 보조 모델을 선택하지 않아 메모리를 사용하지 않습니다");
			expect(side.queryByRole("button", { name: "요약" })).toBeNull();
			await press("모델 선택");
			await fireEvent.click(await screen.findByRole("button", { name: "기억 보조 모델: 사용 안 함" }));
			await fireEvent.click(screen.getAllByRole("option")[1]);
			expect(await screen.findByRole("button", { name: "늘리기" })).toBeInTheDocument();
			await waitFor(async () => expect((await transport.commands.appSettingsGetV1()).memoryModel).not.toBeNull());
		});

		it("기억을 직접 더하고, 여럿을 골라 한꺼번에 중요하게 둔다", async () => {
			const { transport, side, press, pick, type } = await open("기억");
			await pick("더보기", "기억 추가");
			await type(side as never, "기억 추가", "등대 열쇠는 유나에게 있다");
			await press("저장");
			await side.findByText(/등대 열쇠는 유나에게/);
			await fireEvent.input(side.getByRole("searchbox", { name: "메모리 검색" }), { target: { value: "등대 열쇠" } });
			await press("여러 기억 편집");
			await fireEvent.click(await side.findByRole("checkbox", { name: /등대 열쇠/ }));
			expect(side.getByText("1개 선택")).toBeInTheDocument();
			const change = vi.spyOn(transport.commands, "memoryMutateItemV1");
			await press("중요 표시");
			await waitFor(() => expect(change).toHaveBeenCalledOnce());
			expect(change.mock.calls[0][0]).toMatchObject({ kind: "world_fact", action: { action: "pin" } });
			await press("완료");
			expect(await side.findByRole("button", { name: /등대 열쇠.*중요/ })).toBeInTheDocument();
		});
		it("기억 정리는 누를 때만 한 번 부른다", async () => {
			const { transport, main, press, dialog } = await open("기억");
			const start = vi.spyOn(transport.commands, "memoryExtractStartV1");
			await press("요약");
			expect(start).not.toHaveBeenCalled();
			await press("기억 정리", await dialog("기억 정리"));
			await waitFor(() => expect(start).toHaveBeenCalledTimes(1));
			expect(start.mock.calls[0][0]).toMatchObject({ storyId: "story-root", channel: "scene", includeEpisode: true });
			expect(main.queryByRole("button", { name: "멈추기" })).toBeNull();
			expect(main.queryByText("쓰는 중…")).toBeNull();
		});

		it("폰 대화방에서 이전 문자를 두 번 불러와도 읽던 자리를 유지한다", async () => {
			const { side, press } = await open("폰", async c => {
				const storyId = "story-root";
				const participantIds = ["person-me", "person-minji"];
				const { channel } = await c.surfaceUpsertThreadV1({ storyId, channel: "dm:new", surfaceKind: "dm", title: "Minji", participantIds, muted: false });
				for (let i = 1; i <= 121; i++) {
					await c.storyAppendEventV1({ storyId, channel, kind: "assistant", actorId: "person-minji", body: "past-" + i, audienceIds: participantIds });
				}
			});
			await press("연락처");
			await press(/^Minji/);
			await press("대화하기");
			const list = (await side.findByText("past-121")).closest<HTMLElement>(".messages")!;
			const count = () => list.querySelectorAll(".message").length;
			expect(count()).toBe(50);
			Object.defineProperty(list, "scrollHeight", { get: () => count() * 30 });
			Object.defineProperty(list, "clientHeight", { value: 400 });
			list.scrollTop = 10;
			await fireEvent.scroll(list);
			await waitFor(() => expect(count()).toBe(100));
			await waitFor(() => expect(list.scrollTop).toBe(1510));
			list.scrollTop = 0;
			await fireEvent.scroll(list);
			await waitFor(() => expect(count()).toBe(121));
			await waitFor(() => expect(list.scrollTop).toBe(630));
			expect(within(list).getByText("past-1")).toBeInTheDocument();
			expect(within(list).getByText("past-121")).toBeInTheDocument();
		});

		it("폰에서 문자를 보내면 그 사람이 답한다", async () => {
			const { transport, side, press } = await open("폰");
			const start = vi.spyOn(transport.commands, "generateStartV1");
			await press("연락처");
			await press(/^Minji/);
			await press("대화하기");
			await fireEvent.input(await side.findByRole("textbox", { name: "문자" }), { target: { value: "지금 어디야?" } });
			await press("문자 보내기");
			expect(await side.findByText("지금 어디야?")).toBeInTheDocument();
			await waitFor(() => expect(start).toHaveBeenCalled());
			const asked = start.mock.calls[0][0];
			expect(asked).toMatchObject({ speakerIds: ["person-minji"], narrator: null, userMessageBody: "지금 어디야?" });
			expect(asked.channel).toMatch(/^dm:/);
			expect([...asked.audienceIds].sort()).toEqual(["person-me", "person-minji"]);
			await waitFor(() => expect(side.getByRole("button", { name: "문자 보내기" })).toBeInTheDocument(), { timeout: 4000 });
			const { events } = await transport.commands.storyTimelinePageV1({ storyId: "story-root", channel: asked.channel });
			expect(events.map(e => e.actorId)).toEqual(["person-me", "person-minji"]);
			await press("문자 목록으로");
			expect(within(await side.findByRole("list", { name: "문자" })).getAllByText(/Minji/)).not.toHaveLength(0);
			await press("홈으로");
			expect(await side.findByRole("navigation", { name: "폰 앱" })).toBeInTheDocument();
		});

		it("문자의 + 메뉴로 답 없이 보내고, 상대의 말을 적고, 송금을 주고받는다", async () => {
			const { transport, side, press, dialog } = await open("폰");
			const start = vi.spyOn(transport.commands, "generateStartV1");
			await press("연락처");
			await press(/^Minji/);
			await press("대화하기");
			const field = await side.findByRole("textbox", { name: "문자" });
			const menu = async (name: string) => {
				await press("추가");
				await fireEvent.click(within(await side.findByRole("group", { name: "보내기 메뉴" })).getByRole("button", { name }));
				expect(side.queryByRole("group", { name: "보내기 메뉴" })).toBeNull();
			};
			const send = async (text: string) => {
				await fireEvent.input(field, { target: { value: text } });
				await fireEvent.submit(field.closest("form")!);
			};
			await menu("몰래 보내기");
			await send("혼잣말이야");
			expect(await side.findByText("혼잣말이야")).toBeInTheDocument();
			await press("그만하기");
			await menu("사칭");
			await send('<transfer amount="30000">커피값</transfer>');
			expect(await side.findByText("30,000원")).toBeInTheDocument();
			expect(side.getByText("커피값")).toBeInTheDocument();
			await press("그만하기");
			await press("받기");
			expect(await side.findByText("돈을 받았습니다")).toBeInTheDocument();
			expect(side.getByText("받음")).toBeInTheDocument();
			expect(side.queryByRole("button", { name: "받기" })).toBeNull();
			expect(start).not.toHaveBeenCalled();
			await menu("송금");
			const ask = await dialog("송금");
			await fireEvent.input(ask.getByRole("spinbutton"), { target: { value: "5000" } });
			await fireEvent.submit(ask.getByRole("spinbutton").closest("form")!);
			await waitFor(() => expect(start.mock.calls[0]?.[0].userMessageBody).toBe('<transfer amount="5000"></transfer>'));
		});

		it("예약한 메시지는 때가 되면 한 번 나가고, 그전에는 취소할 수 있다", async () => {
			const { transport, side, press, dialog, meta } = await open("폰");
			const start = vi.spyOn(transport.commands, "generateStartV1");
			await press("연락처");
			await press(/^Minji/);
			await press("대화하기");
			await fireEvent.input(await side.findByRole("textbox", { name: "문자" }), { target: { value: "생일 축하해" } });
			const plan = async () => {
				await press("추가");
				await press("예약");
				return dialog("메시지 예약");
			};
			const ask = await plan();
			expect(ask.getByRole("textbox", { name: "문자" })).toHaveValue("생일 축하해");
			await press("1시간 뒤", ask);
			await fireEvent.submit(ask.getByRole("textbox", { name: "문자" }).closest("form")!);
			const waiting = within(await side.findByRole("group", { name: "예약한 메시지" }));
			expect(waiting.getByText("생일 축하해")).toBeInTheDocument();
			expect(side.getByRole("textbox", { name: "문자" })).toHaveValue("");
			await waitFor(async () => expect((await meta()).later).toHaveLength(1));
			await fireEvent.click(waiting.getByRole("button", { name: "예약 취소" }));
			await waitFor(async () => expect(await meta()).not.toHaveProperty("later"));
			expect(start).not.toHaveBeenCalled();

			// One whose time has come goes out by itself, once.
			const room = (await transport.commands.surfaceListThreadsV1("story-root", "person-me")).find(x => x.participantIds.includes("person-minji"))!;
			const due = { id: "late-1", story: "story-root", channel: room.channel, to: ["person-minji"], body: "일어났어?", attachments: [], at: Date.now() - 1000, reply: true };
			await transport.commands.storyUpdateV1({ id: "story-root", metaJson: JSON.stringify({ later: [due, { ...due, id: "copied", story: "another" }] }) });
			cleanup();
			vi.useFakeTimers({ shouldAdvanceTime: true });
			try {
				render(App, { transport });
				await vi.advanceTimersByTimeAsync(16_000);
				await waitFor(() => expect(start).toHaveBeenCalled());
				await vi.advanceTimersByTimeAsync(31_000);
			} finally {
				vi.useRealTimers();
			}
			expect(start.mock.calls.map(c => [c[0].requestId, c[0].userMessageBody, c[0].channel])).toEqual([["late-1", "일어났어?", room.channel]]);
		});

		it("대화방 메뉴에서 초대하고, 고정하고, 알림을 끄고, 방을 지운다", async () => {
			const { transport, side, press, dialog, meta } = await open("폰");
			await press("연락처");
			await press(/^Minji/);
			await press("대화하기");
			const field = await side.findByRole("textbox", { name: "문자" });
			const pick = async (name: string) => {
				await press("대화방 메뉴");
				await fireEvent.click(await side.findByRole("menuitem", { name }));
			};
			await press("알림 끄기");
			expect(await side.findByRole("button", { name: "알림 켜기" })).toBeInTheDocument();
			await pick("대화방 고정");
			const channel = (await transport.commands.surfaceListThreadsV1("story-root", "person-me")).find(x => x.participantIds.includes("person-minji"))!.channel;
			await waitFor(async () => expect((await meta()).rooms).toEqual({ [channel]: { pinned: true } }));
			await pick("배경화면");
			await press("하늘", await dialog("배경화면"));
			await waitFor(async () => expect((await meta()).rooms).toEqual({ [channel]: { pinned: true, ground: "sky" } }));
			await fireEvent.input(field, { target: { value: "/send 지울 말" } });
			await fireEvent.submit(field.closest("form")!);
			expect(await side.findByText("지울 말")).toBeInTheDocument();
			await pick("대화방 삭제");
			await press("삭제", await dialog("이 대화방을 삭제할까요?"));
			await waitFor(async () => expect((await transport.commands.storyTimelinePageV1({ storyId: "story-root", channel })).events).toHaveLength(0));
			expect(await side.findByRole("list", { name: "문자" })).toBeInTheDocument();
		});

		it("전화를 걸면 상대가 먼저 받고, 끊으면 문자방에 통화한 시간이 남는다", async () => {
			const { transport, side, press } = await open("폰");
			const start = vi.spyOn(transport.commands, "generateStartV1");
			await press("연락처");
			await press(/^Minji/);
			await press("대화하기");
			await press("전화 걸기");
			const call = within(await side.findByRole("region", { name: "Minji와 통화" }));
			await waitFor(() => expect(start).toHaveBeenCalledTimes(1));
			const [asked] = start.mock.calls[0];
			expect(asked).toMatchObject({ speakerIds: ["person-minji"], narrator: null, userMessageBody: "(전화를 걸었다)" });
			expect(asked.channel).toMatch(/^call:p_/);
			const say = call.getByRole("textbox", { name: "할 말" });
			await waitFor(() => expect(say).toBeEnabled(), { timeout: 4000 });
			expect(call.getByRole("timer")).toHaveTextContent(/^0:0\d$/);
			expect(call.queryByText("(전화를 걸었다)")).toBeNull();
			await fireEvent.input(say, { target: { value: "잘 들려?" } });
			await fireEvent.submit(say.closest("form")!);
			expect(await call.findByText("잘 들려?")).toBeInTheDocument();
			await press("전화 끊기");
			expect(await side.findByRole("textbox", { name: "문자" })).toBeInTheDocument();
			expect(await side.findByText("통화")).toBeInTheDocument();
			const { events } = await transport.commands.storyTimelinePageV1({ storyId: "story-root", channel: asked.channel.replace("call:", "dm:") });
			expect(events.at(-1)!.body).toMatch(/^<call>0:0\d<\/call>$/);
		});

		it("선톡은 켤 때만 바로 살펴보고, 스케줄은 눌러서도 만든다", async () => {
			const { transport, press, side } = await open("폰", async c => {
				const { updatedAtMs: _, failing: __, ...policy } = await c.scheduleGetProactivePolicyV1("story-root");
				await c.scheduleSetProactivePolicyV1({ ...policy, enabled: false });
			});
			let finish = () => {};
			const look = vi.spyOn(transport.commands, "outreachLookV1").mockImplementation(() => new Promise(done => (finish = () => done(null))));
			const write = vi.spyOn(transport.commands, "routineGenerateV1");
			await press("스케줄");
			const first = await side.findByRole("switch", { name: "선톡" });
			await waitFor(() => expect(first).not.toBeChecked());
			await fireEvent.click(first);
			await waitFor(() => expect(look.mock.calls).toEqual([["story-root", "1", "1"]]));
			expect(await side.findByText(/^(Yuna, Minji|Minji, Yuna)의 스케줄을 만드는 중/)).toBeInTheDocument();
			finish();
			await press("Yuna의 스케줄 만들기");
			await waitFor(() => expect(write.mock.calls.map(c => c[1])).toEqual(["person-yuna"]));
			await fireEvent.click(first);
			await waitFor(() => expect(first).not.toBeChecked());
			expect(look).toHaveBeenCalledTimes(1);
		});

		it("폰에서 만나기로 하면 장면이 이어진다", async () => {
			const { main, side, press, dialog, type } = await open("폰");
			await press("연락처");
			await press(/^Yuna/);
			await press("대화하기");
			await press("추가");
			await press("만나러 가기");
			const ask = await dialog("만나러 가기");
			await type(ask, "장소", "항구");
			await press("장면으로 이동", ask);
			expect(await main.findByText("항구에서 만났다.")).toBeInTheDocument();
			expect(side).toBeDefined();
		});

		it("단체방을 만들고, 피드에 글과 댓글을 올린다", async () => {
			const { transport, side, press, dialog, type } = await open("폰");
			await press(/^문자/);
			await press("단체방 만들기");
			const ask = await dialog("단체방 만들기");
			for (const box of ask.getAllByRole("checkbox")) await fireEvent.click(box);
			await press("만들기", ask);
			await press("문자 목록으로");
			expect(await side.findByRole("button", { name: /Yuna, |Minji, / })).toBeInTheDocument();
			await press("홈으로");
			await press("피드");
			expect(side.queryByRole("textbox", { name: "무슨 일이 있었나요?" })).toBeNull();
			await fireEvent.click(side.getAllByRole("button", { name: "글쓰기" })[0]);
			const compose = await dialog("글쓰기");
			await type(compose, "무슨 일이 있었나요?", "비 갠 항구");
			await press("올리기", compose);
			await side.findByText("비 갠 항구");
			expect(screen.queryByRole("dialog", { name: "글쓰기" })).toBeNull();
			await press("좋아요");
			await side.findByRole("button", { name: /좋아요 1/ });
			await press("댓글");
			await type(side as never, "댓글", "예쁘다");
			await fireEvent.submit(side.getByRole("textbox", { name: "댓글" }).closest("form")!);
			await side.findByText("예쁘다");
			expect((await transport.commands.surfaceSnsListFeedV1({ storyId: "story-root", channel: "feed", viewerIds: ["person-me"] }))[0].comments).toHaveLength(1);
			const refresh = vi.spyOn(transport.commands, "phoneFeedRefreshV1");
			await press("피드 새로고침");
			await side.findByText("오늘 바람이 참 좋다");
			await side.findByText("나도 그렇게 생각해!");
			expect(refresh).toHaveBeenCalledTimes(1);
			await side.findByRole("button", { name: /좋아요 2/ });
		});

		it("밤을 넘기는 스케줄은 이틀로 나뉜다", async () => {
			const { transport, side, press, dialog, type } = await open("폰", async c => {
				await c.scheduleSetProactivePolicyV1({ storyId: "story-root", enabled: false, quietStartMinute: 1380, quietEndMinute: 420, minCooldownMs: "1800000", busyDebounceMs: "300000", maxDailyProactive: 5, chattinessMilli: 500 });
			});
			const routine = vi.spyOn(transport.commands, "scheduleUpsertRoutineV1");
			await press("스케줄");
			await press("스케줄 추가");
			const ask = await dialog("스케줄");
			await type(ask, "일정", "야간 근무");
			await fireEvent.input(ask.getByLabelText("시작"), { target: { value: "22:00" } });
			await fireEvent.input(ask.getByLabelText("종료"), { target: { value: "06:00" } });
			await press("저장", ask);
			await waitFor(() => expect(routine.mock.calls.map(c => [c[0].startMinute, c[0].endMinute])).toEqual([[1320, 1440], [0, 360]]));
		});

		it("스토리 설정에서 등장인물을 칩으로 빼고, 선톡을 켜고 끈다", async () => {
			const { transport, side, press } = await open("개요");
			const cast = () => within(side.getByRole("group", { name: "등장인물" }));
			const enabled = async () => (await transport.commands.scheduleGetProactivePolicyV1("story-root")).enabled;
			const before = await enabled();
			expect(side.queryByRole("group", { name: "등장인물" })).toBeNull();
			await press("스토리 설정");
			await fireEvent.click(await side.findByRole("switch", { name: "선톡" }));
			await waitFor(async () => expect(await enabled()).toBe(!before));
			await fireEvent.click(cast().getByRole("button", { name: "Yuna 제거" }));
			await waitFor(() => expect(cast().queryByText("Yuna")).toBeNull());
			await press("등장인물 추가");
			expect(await screen.findByRole("dialog", { name: "등장인물 추가" })).toBeInTheDocument();
		});

		it("선톡이 이어서 실패해 멈추면 알리고, 다시 켤 수 있다", async () => {
			const { transport, side, press } = await open("개요", async c => {
				const now = await c.scheduleGetProactivePolicyV1("story-root");
				vi.spyOn(c, "scheduleGetProactivePolicyV1").mockResolvedValue({ ...now, enabled: true, failing: true });
			});
			const save = vi.spyOn(transport.commands, "scheduleSetProactivePolicyV1");
			expect(await side.findByText(/선톡을 멈췄습니다/)).toBeInTheDocument();
			await press("다시 켜기");
			await waitFor(() => expect(side.queryByText(/선톡을 멈췄습니다/)).toBeNull());
			expect(save.mock.calls[0][0]).toMatchObject({ storyId: "story-root", enabled: true });
		});

		it("쓰던 글은 다른 곳에 다녀오거나 앱을 다시 켜도 남고, 문자방마다 따로다", async () => {
			const { transport, side, main, press } = await open("폰");
			await fireEvent.input(main.getByRole("textbox", { name: "다음에 무슨 일이 일어날까요?" }), { target: { value: "비가 그치면" } });
			await press("연락처");
			await press(/^Minji/);
			await press("대화하기");
			await fireEvent.input(await side.findByRole("textbox", { name: "문자" }), { target: { value: "내일 봐" } });
			await press("문자 목록으로");
			await press("홈으로");
			await press("연락처");
			await press(/^Minji/);
			await press("대화하기");
			expect(await side.findByRole("textbox", { name: "문자" })).toHaveValue("내일 봐");
			await fireEvent.click(within(await nav()).getByRole("link", { name: "홈" }));
			cleanup();
			history.replaceState(null, "", "#/story/story-root");
			render(App, { transport });
			expect(await screen.findByRole("textbox", { name: "다음에 무슨 일이 일어날까요?" })).toHaveValue("비가 그치면");
		});

		it("개요에서 이 이야기의 로어북을 만들면 붙고, 열려서 쓸 수 있다", async () => {
			const { transport, side, main, pick } = await open("개요");
			expect(side.queryByRole("tab", { name: "월드인포" })).toBeNull();
			await pick("이 이야기 전용에 추가", "새 로어북");
			await main.findAllByRole("heading", { level: 2, name: "Bookstore Saturday의 세계" });
			const { lorebookIds } = await transport.commands.storyGetLibraryBindingV1("story-root");
			expect(location.hash).toBe(`#/world/${lorebookIds.at(-1)}`);
		});

		it("오른쪽 사이드바에는 상태창 탭이 없고, 정규식 행과 편집 대화상자에는 상태창 변환 단추가 없다", async () => {
			const { side, press } = await open("개요", c =>
				c.libraryUpsertV1({
					kind: "regex",
					name: "전역 정규식",
					scope: "global",
					enabled: true,
					sortOrder: 0,
					dataJson: JSON.stringify([{ scriptName: "상태 치환", findRegex: "/\\[HP:(\\d+)\\]/g", replaceString: "$1", placement: [2] }]),
				}),
			);
			expect(side.queryByRole("tab", { name: "상태창" })).toBeNull();
			expect(side.queryByRole("button", { name: /상태창으로/ })).toBeNull();
			expect(side.queryByRole("button", { name: "변수 상태창으로 바꾸기" })).toBeNull();
			await press("상태 치환 편집");
			const dlg = within(await screen.findByRole("dialog", { name: "정규식 편집" }));
			expect(dlg.queryByRole("button", { name: /상태창/ })).toBeNull();
		});

		it("이야기마다 글자 크기와 글꼴을 다르게 둔다", async () => {
			const { side: sidebar, main, press, meta, dialog } = await open("개요");
			expect(sidebar.queryByRole("tab", { name: "테마" })).toBeNull();
			await press("이야기 테마");
			const side = await dialog("이야기 테마");
			await fireEvent.input(side.getByRole("slider", { name: "글자 크기 (%)" }), { target: { value: "120" } });
			await fireEvent.change(side.getByRole("combobox", { name: "글꼴" }), { target: { value: "serif" } });
			await waitFor(async () => expect((await meta()).look).toMatchObject({ size: 120, font: "serif" }), { timeout: 2000 });
			await waitFor(() => expect(main.getByText(/meet at the bookstore/).closest(".story")!.getAttribute("style")).toContain("--font-serif"));
			const typed = side.getByRole("spinbutton", { name: "줄 간격 직접 입력" });
			expect(typed).toHaveValue(null);
			await fireEvent.change(typed, { target: { value: "9" } });
			expect(typed).toHaveValue(2.3);
			await fireEvent.change(typed, { target: { value: "1.72" } });
			await waitFor(async () => expect((await meta()).look).toMatchObject({ size: 120, line: 1.72 }), { timeout: 2000 });
			await press("줄 간격 초기화", side);
			await waitFor(async () => expect((await meta()).look).toMatchObject({ size: 120, line: null }), { timeout: 2000 });
			await press("초기화", side);
			await waitFor(async () => expect(await meta()).not.toHaveProperty("look"), { timeout: 2000 });
		});

		it("이야기마다 테마를 정하면 그 이야기에서만 입고, 일코 모드에서는 입지 않는다", async () => {
			const { transport, side: sidebar, meta, press, dialog } = await open("개요");
			expect(sidebar.queryByRole("tab", { name: "테마" })).toBeNull();
			await press("스토리 설정");
			const setting = await dialog("스토리 설정");
			expect(setting.queryByRole("slider", { name: "글자 크기 (%)" })).toBeNull();
			expect(setting.queryByRole("button", { name: /^테마:/ })).toBeNull();
			await press("닫기", setting);
			await press("이야기 테마");
			const side = await dialog("이야기 테마");
			const worn = () => document.documentElement.dataset.theme;
			await fireEvent.click(side.getByRole("button", { name: "테마: 앱 테마 따르기" }));
			await fireEvent.click(side.getByRole("option", { name: "흰 배경" }));
			await waitFor(() => expect(worn()).toBe("white"));
			expect((await meta()).theme).toBe("white");
			expect((await transport.commands.appSettingsGetV1()).theme).toBe("butter");
			await fireEvent.click(side.getByRole("button", { name: "닫기" }));
			await fireEvent.click(within(await nav()).getByRole("link", { name: "홈" }));
			await waitFor(() => expect(worn()).toBe("butter"));
			cleanup();
			await transport.commands.notifySetSettingsV1({ ...(await transport.commands.notifyGetSettingsV1()), disguiseMode: true });
			history.replaceState(null, "", "#/story/story-root");
			render(App, { transport });
			await nav();
			await waitFor(() => expect(worn()).toBe("kakao"));
			await transport.commands.notifySetSettingsV1({ ...(await transport.commands.notifyGetSettingsV1()), disguiseMode: false });
		});

		it("본문 설정에서 이야기의 그림 테마 표지 그림을 끌 수 있다", async () => {
			const { transport, press, dialog } = await open("개요");
			await press("이야기 테마");
			const setting = await dialog("이야기 테마");
			await press("테마: 앱 테마 따르기", setting);
			await fireEvent.click(setting.getByRole("option", { name: "꽃 입장권" }));
			await waitFor(() => expect(document.documentElement.dataset.theme).not.toBe("butter"));
			await press("닫기", setting);
			await press("이야기 테마");
			const reading = await dialog("이야기 테마");
			await fireEvent.click(await reading.findByRole("switch", { name: "표지 그림" }));
			await waitFor(async () => expect((await transport.commands.appSettingsGetV1()).themePicture).toBe(false));
		});

		it("그림 탭은 이야기에 붙인 그림을 모으고, 크게 보다가 그 장면으로 간다", async () => {
			URL.createObjectURL ??= () => "blob:picture";
			const { transport, main, side, press, meta } = await open("이미지", async c => {
				const { sha256 } = await c.blobPutV1({ mimeType: "image/png", dataB64: "cGlj" });
				await c.storyAppendEventV1({ storyId: "story-root", channel: "scene", kind: "user", actorId: "person-me", audienceIds: ["person-me", "person-yuna"], body: "그림이야", metaJson: JSON.stringify({ attachments: [sha256] }) });
			});
			await fireEvent.click(side.getByRole("radio", { name: "이야기" }));
			await press(/크게 보기/);
			await fireEvent.contextMenu(await screen.findByRole("button", { name: "확대" }));
			await fireEvent.click(await screen.findByRole("menuitem", { name: "챕터 배너로 설정" }));
			await fireEvent.click(within(screen.getByRole("button", { name: "확대" }).closest("dialog")!).getByRole("button", { name: "닫기" }));
			await waitFor(async () => expect(Object.keys((await meta()).chapters.banners)).toEqual(["0"]));
			await fireEvent.click(side.getByRole("tab", { name: "목차" }));
			expect(await within(await side.findByRole("region", { name: "시작" })).findByRole("img")).toBeInTheDocument();
			await fireEvent.click(side.getByRole("tab", { name: "이미지" }));
			await press(/크게 보기/);
			await fireEvent.contextMenu(await screen.findByRole("button", { name: "확대" }));
			await fireEvent.click(await screen.findByRole("menuitem", { name: "이 장면으로 이동" }));
			await waitFor(() => expect(main.getByText("그림이야").closest("[data-seq]")).toHaveClass("marked"));
			expect(transport).toBeDefined();
		});
	});

	it("번역과 음성, 그림은 켜야 메뉴에 나오고, 그린 그림은 메시지 아래에 붙는다", async () => {
		history.replaceState(null, "", "#/story/story-root");
		const transport = createMockTransport();
		const { media } = await transport.commands.appSettingsGetV1();
		await transport.commands.storyAddCastMemberV1("story-root", "person-yuna");
		await transport.commands.appSettingsSetV1({ media: { ...media, translation: { ...media.translation, enabled: true, profileId: "p" }, image: { ...media.image, enabled: true, profileId: "p" } } });
		const draw = vi.spyOn(transport.commands, "imageGenerateV1");
		render(App, { transport });
		await nav();
		const main = within(screen.getByRole("main"));
		const choose = async (item: string) => {
			await fireEvent.click(await main.findByRole("button", { name: "Me 메시지 메뉴" }));
			await fireEvent.click(await main.findByRole("menuitem", { name: item }));
		};
		await choose("번역");
		expect(await main.findByText(/^\[Korean\] Let's meet/)).toBeInTheDocument();
		await choose("원문 보기");
		expect(await main.findByText(/^Let's meet at the bookstore/)).toBeInTheDocument();
		await fireEvent.click(main.getByRole("button", { name: "Me 메시지 메뉴" }));
		expect(main.queryByRole("menuitem", { name: "음성으로 듣기" })).toBeNull();
		await fireEvent.click(main.getByRole("menuitem", { name: "장면 그리기" }));
		const ask = within(await screen.findByRole("dialog", { name: "장면 그리기" }));
		await fireEvent.click(ask.getByRole("button", { name: "장면 설명 받기" }));
		await waitFor(() => expect(ask.getByRole("textbox")).toHaveValue("a lighthouse in fog, soft light"));
		await fireEvent.click(ask.getByRole("button", { name: "그리기" }));
		await waitFor(() =>
			expect(draw).toHaveBeenCalledWith({
				requestId: expect.stringMatching(/.+/),
				prompt: "a lighthouse in fog, soft light",
				storyId: "story-root",
				afterSeq: "1",
				expectedVisibilityEpoch: "1",
				expectedRestoreGeneration: "1",
			}),
		);
	});

	it("유틸 프롬프트를 새 창에서 고치고, 기본값으로 되돌린다", async () => {
		history.replaceState(null, "", "#/settings/chat");
		const transport = createMockTransport();
		render(App, { transport });
		const first = (await transport.commands.appSettingsGetV1()).utilityPrompts.ghostwrite;
		const saved = async () => (await transport.commands.appSettingsGetV1()).utilityPrompts.ghostwrite;
		const open = async () => {
			await advanced();
			await fireEvent.click(await screen.findByRole("button", { name: "글쓰기 프롬프트 관리" }));
			const list = within(await screen.findByRole("dialog", { name: "글쓰기 프롬프트" }));
			expect(list.getAllByRole("listitem")).toHaveLength(6);
			await fireEvent.click(list.getByRole("button", { name: /^대필/ }));
			return within(await screen.findByRole("dialog", { name: "대필" }));
		};
		expect(screen.queryByRole("textbox", { name: "대필" })).toBeNull();
		let dialog = await open();
		await fireEvent.input(dialog.getByRole("textbox"), { target: { value: "Write one short line." } });
		await fireEvent.click(dialog.getByRole("button", { name: "완료" }));
		await waitFor(async () => expect(await saved()).toBe("Write one short line."));
		dialog = await open();
		expect(dialog.getByRole("textbox")).toHaveValue("Write one short line.");
		await fireEvent.click(dialog.getByRole("button", { name: "기본값으로" }));
		await waitFor(() => expect(dialog.getByRole("textbox")).toHaveValue(first));
		expect(await saved()).toBe(first);
		await fireEvent.input(dialog.getByRole("textbox"), { target: { value: "Kept on the way back." } });
		await fireEvent.click(dialog.getByRole("button", { name: "뒤로" }));
		await waitFor(async () => expect(await saved()).toBe("Kept on the way back."));
		expect(within(await screen.findByRole("dialog", { name: "글쓰기 프롬프트" })).getAllByRole("listitem")).toHaveLength(6);
	});

	it("답변 아래에 쓴 모델과 걸린 시간이 보이고, 내 글과 일코 모드에는 보이지 않는다", async () => {
		const transport = createMockTransport();
		const say = (kind: string, body: string, written?: object) => transport.commands.storyAppendEventV1({ storyId: "story-root", channel: "scene", kind, actorId: kind === "user" ? "person-me" : "person-yuna", audienceIds: ["person-me", "person-yuna"], body, metaJson: written ? JSON.stringify({ written }) : null });
		await say("assistant", "비가 그쳤다.", { model: "anthropic/sonnet-5-6", ms: 9712 });
		await say("assistant", "오래 걸린 답.", { model: "opus-5-6", ms: 65_200 });
		await say("assistant", "멈춘 답.", { model: "opus-5-6" });
		await say("assistant", "예전 답.");
		await say("user", "내가 쓴 글.");
		const foot = async (body: string) => (await screen.findByText(body)).closest("article")!.querySelector("footer")!;
		const facts = async (body: string) => [...(await foot(body)).querySelectorAll("[data-part=message-facts]")].map(e => e.textContent?.trim());
		history.replaceState(null, "", "#/story/story-root");
		render(App, { transport });
		expect(await facts("비가 그쳤다.")).toEqual(["sonnet-5-6", "9.7초"]);
		expect((await foot("비가 그쳤다.")).querySelector("[title*='anthropic/sonnet-5-6']")).not.toBeNull();
		expect(await facts("오래 걸린 답.")).toEqual(["opus-5-6", "1분 5초"]);
		expect(await facts("멈춘 답.")).toEqual(["opus-5-6"]);
		expect(await facts("예전 답.")).toEqual([]);
		expect(await facts("내가 쓴 글.")).toEqual([]);
		cleanup();
		await transport.commands.notifySetSettingsV1({ ...(await transport.commands.notifyGetSettingsV1()), disguiseMode: true });
		render(App, { transport });
		await screen.findByText("비가 그쳤다.");
		await waitFor(async () => expect(await facts("비가 그쳤다.")).toEqual([]));
	});

	describe("메시지의 모습", () => {
		async function open(prepare?: (t: ReturnType<typeof createMockTransport>) => Promise<unknown>) {
			const transport = createMockTransport();
			await prepare?.(transport);
			history.replaceState(null, "", "#/story/story-root");
			render(App, { transport });
			await screen.findByRole("heading", { level: 1, name: "Bookstore Saturday" });
			const main = within(screen.getByRole("main"));
			await main.findByText(/meet at the bookstore/);
			return { transport, main };
		}
		const look = async (t: ReturnType<typeof createMockTransport>, patch: object) => t.commands.appSettingsSetV1({ messageLook: { ...(await t.commands.appSettingsGetV1()).messageLook, ...patch } });
		const say = (t: ReturnType<typeof createMockTransport>, channel: string, body: string) => t.commands.storyAppendEventV1({ storyId: "story-root", channel, kind: "assistant", actorId: "person-minji", audienceIds: ["person-me", "person-minji"], body });

		it("이름 옆에 쓴 시간이, 프로필 아래에 번호가 보이고, 끄면 사라진다", async () => {
			const first = await open();
			const entry = first.main.getByText(/meet at the bookstore/).closest("article")!;
			expect(entry.querySelector("time")).toHaveAttribute("title");
			expect(entry.querySelector("[data-part=message-id]")).toHaveTextContent("#1");
			expect(within(entry).queryByText(/토큰/)).toBeNull();
			cleanup();
			const { main } = await open(t => look(t, { showTime: false, showNumber: false, showTokens: true }));
			const again = main.getByText(/meet at the bookstore/).closest("article")!;
			expect(again.querySelector("time")).toBeNull();
			expect(again.querySelector("[data-part=message-id]")).toBeNull();
			expect(await within(again).findByText(/^\d+ 토큰$/)).toBeInTheDocument();
		});

		it("앞의 메시지를 아직 읽어 오지 않은 긴 이야기에서도 번호가 맞다", async () => {
			const { main } = await open(async t => {
				for (let i = 0; i < 60; i++) await say(t, "scene", `line ${i}`);
				const { events } = await t.commands.storyTimelinePageV1({ storyId: "story-root", limit: 1 });
				await t.commands.storyMutateEventV1({ storyId: "story-root", seq: events[0].seq, mutation: { op: "editBody", body: "meet at the bookstore, the last" } });
			});
			const last = main.getByText(/the last$/).closest("article")!;
			const side = within(await screen.findByRole("complementary", { name: "이야기 정보" }));
			await fireEvent.click(side.getByRole("tab", { name: "목차" }));
			const total = (await side.findAllByRole("listitem")).length;
			expect(total).toBeGreaterThan(60);
			await waitFor(() => expect(last.querySelector("[data-part=message-id]")).toHaveTextContent(`#${total}`));
		});

		it("문자는 몇 건을 나눴다고만 보이고, 누르면 그 대화방이 열린다", async () => {
			const { main } = await open(async t => {
				await t.commands.surfaceUpsertThreadV1({ storyId: "story-root", channel: "dm:new", surfaceKind: "dm", title: "Minji", participantIds: ["person-me", "person-minji"], muted: false });
				const [thread] = (await t.commands.surfaceListThreadsV1("story-root", "person-me")).filter(x => x.surfaceKind === "dm");
				await say(t, "scene", "잠깐만.");
				for (const body of ["도착했어", "어디야?", "입구 앞"]) await say(t, thread.channel, body);
			});
			expect(main.queryByText("도착했어")).toBeNull();
			const line = await main.findByRole("button", { name: /Minji.* 문자 3건을 나눴다/ });
			await fireEvent.click(line);
			const side = within(await screen.findByRole("complementary", { name: "이야기 정보" }));
			expect(await side.findByRole("textbox", { name: "문자" })).toBeInTheDocument();
			expect(await side.findByText("입구 앞")).toBeInTheDocument();
		});

		it("메시지 스타일과 프로필 모양은 테마 설정에서 고르고, 일코 모드에서는 테마를 따른다", async () => {
			const transport = createMockTransport();
			history.replaceState(null, "", "#/settings/theme");
			render(App, { transport });
			const sample = await screen.findByRole("group", { name: "미리보기" });
			await fireEvent.change(screen.getByRole("combobox", { name: "메시지 스타일" }), { target: { value: "card" } });
			await fireEvent.change(screen.getByRole("combobox", { name: "캐릭터 프로필 모양" }), { target: { value: "none" } });
			await waitFor(() => expect(document.documentElement).toHaveAttribute("data-messages", "card"));
			await waitFor(() => expect(sample.querySelectorAll("[data-part=message-face]")).toHaveLength(1));
			expect((await transport.commands.appSettingsGetV1()).messageLook).toMatchObject({ style: "card", characterFace: "none", personaFace: "circle" });
			await fireEvent.click(await screen.findByRole("switch", { name: "일코 모드" }));
			await waitFor(() => expect(document.documentElement).toHaveAttribute("data-messages", "bubble"));
		});

		it("번역 설정의 언어는 보이고 세부 프롬프트만 고급 설정에서 편집한다", async () => {
			const transport = createMockTransport();
			const { media } = await transport.commands.appSettingsGetV1();
			await transport.commands.appSettingsSetV1({ media: { ...media, translation: { ...media.translation, enabled: true, profileId: "prof-fake-default" } }, utilityPrompts: { translate: "Original translation prompt" } });
			history.replaceState(null, "", "#/settings/chat");
			render(App, { transport });
			expect(await screen.findByRole("combobox", { name: "응답을 번역할 언어" })).toBeVisible();
			const prompt = await screen.findByLabelText("번역 프롬프트 관리");
			expect(prompt).not.toBeVisible();
			await advanced("고급 설정 · 번역");
			expect(prompt).toBeVisible();
			await fireEvent.click(prompt);
			expect(await screen.findByRole("textbox", { name: "번역 프롬프트" })).toHaveValue("Original translation prompt");
		});

		it("기능마다 설정 화면이 따로 있고, 지시문은 그것을 쓰는 기능의 화면에 있다", async () => {
			const transport = createMockTransport();
			await transport.commands.appSettingsSetV1({ utilityPrompts: { call: "mine" } });
			history.replaceState(null, "", "#/settings/phone");
			render(App, { transport });
			await advanced();
			await fireEvent.click(await screen.findByRole("button", { name: "폰 프롬프트 관리" }));
			await fireEvent.click(await screen.findByRole("button", { name: /^전화 통화/ }));
			expect(await screen.findByRole("textbox", { name: "전화 통화" })).toHaveValue("mine");
			await fireEvent.click(screen.getByRole("button", { name: "완료" }));
			expect(screen.queryByRole("button", { name: "글쓰기 프롬프트 관리" })).toBeNull();
			const list = within(screen.getByRole("navigation", { name: "설정 목록" }));
			for (const name of ["대화", "폰", "프리셋"]) expect(list.getByRole("link", { name })).toBeInTheDocument();
			for (const name of ["알림", "메모리", "그림체", "번역", "음성", "이미지", "상태창", "빠른 답장", "정규식"]) expect(list.queryByRole("link", { name })).toBeNull();
			await setting("대화");
			for (const name of ["번역", "음성", "이미지 생성"]) expect(await screen.findByRole("button", { name: `${name}: 사용 안 함` })).toBeInTheDocument();
			const writing = await screen.findByLabelText("글쓰기 프롬프트 관리");
			expect(writing).not.toBeVisible();
			await advanced();
			expect(writing).toBeVisible();
			for (const name of ["상태창", "빠른 답장", "정규식"]) {
				await fireEvent.click(await screen.findByRole("button", { name: `${name} 관리` }));
				expect(await screen.findByRole("heading", { level: 2, name })).toBeInTheDocument();
				await fireEvent.click(screen.getByRole("button", { name: "뒤로" }));
			}
			await fireEvent.click(await screen.findByRole("button", { name: "이야기 카드 관리" }));
			expect(await screen.findByRole("heading", { level: 2, name: "이야기 카드" })).toBeInTheDocument();
			expect(list.getByRole("link", { name: "대화" })).toHaveAttribute("aria-current", "page");
			await fireEvent.click(screen.getByRole("button", { name: "뒤로" }));
			expect(await screen.findByRole("heading", { level: 2, name: "대화" })).toBeInTheDocument();
		});
	});

	describe("내 테마", () => {
		async function gallery() {
			history.replaceState(null, "", "#/settings/theme/gallery");
			const transport = createMockTransport();
			render(App, { transport });
			const choose = async (theme: string, item: string) => {
				await fireEvent.click(await screen.findByRole("button", { name: `${theme} 메뉴` }));
				await fireEvent.click(await screen.findByRole("menuitem", { name: item }));
			};
			const mine = async () => await transport.commands.libraryListV1("theme", false);
			await screen.findByRole("radiogroup", { name: "테마" });
			return { transport, choose, mine };
		}
		it("앱의 테마는 복제만 되고, 복제한 것은 새 페이지에서 미리 보며 고치고 지운다", async () => {
			const { choose, mine } = await gallery();
			await fireEvent.click(screen.getByRole("button", { name: "흰 배경 메뉴" }));
			expect(screen.queryByRole("menuitem", { name: "테마 편집" })).toBeNull();
			await fireEvent.click(screen.getByRole("menuitem", { name: "복제" }));
			await screen.findByRole("radio", { name: "흰 배경 사본" });
			await choose("흰 배경 사본", "테마 편집");
			const [{ id }] = await mine();
			expect(location.hash).toBe(`#/settings/theme/${id}`);
			const preview = await screen.findByRole("region", { name: "미리보기" });
			expect(preview.querySelector("[data-theme]")).toHaveAttribute("data-theme", id);
			await fireEvent.input(screen.getByRole("textbox", { name: "이름" }), { target: { value: "바다" } });
			await fireEvent.input(screen.getByLabelText("본문 배경"), { target: { value: "#123456" } });
			expect(document.getElementById("own-themes")!.textContent).toContain("--color-main:#123456");
			expect(document.documentElement.dataset.theme).toBe("butter");
			await fireEvent.change(screen.getByRole("combobox", { name: "메시지 스타일" }), { target: { value: "card" } });
			await fireEvent.change(screen.getByRole("combobox", { name: "캐릭터 프로필 모양" }), { target: { value: "portrait" } });
			await fireEvent.input(screen.getByRole("slider", { name: "글자 크기 (%)" }), { target: { value: "130" } });
			await waitFor(async () => expect(JSON.parse((await mine())[0].dataJson).appearance).toMatchObject({ message: { style: "card", characterFace: "portrait" }, textSize: 130 }), { timeout: 2000 });
			await waitFor(async () => expect((await mine())[0]).toMatchObject({ name: "바다" }), { timeout: 2000 });
			await fireEvent.click(screen.getByRole("button", { name: "이 테마 적용" }));
			await waitFor(() => expect(document.documentElement.dataset.theme).toBe(id));
			expect(document.documentElement.dataset.messages).toBe("card");
			expect(document.documentElement.style.getPropertyValue("--text-story")).toContain("var(--font-16) * 1.3");
			await fireEvent.click(screen.getByRole("button", { name: "테마 갤러리로" }));
			await choose("바다", "삭제…");
			await fireEvent.click(within(await asked()).getByRole("button", { name: "삭제" }));
			await waitFor(() => expect(document.documentElement.dataset.theme).toBe("butter"));
			await waitFor(() => expect(document.getElementById("own-themes")!.textContent).toBe(""));
			expect(document.documentElement.dataset.messages).toBe("plain");
			expect(document.documentElement.style.getPropertyValue("--text-story")).not.toContain("1.3");
		});
		it.each([false, true])("manages named CSS snippets independently from the theme settings summary (narrow=%s)", async narrow => {
			setNarrow(narrow);
			const transport = createMockTransport();
			const snippets = [
				{ id: "a", name: "Red name", region: "message-name", enabled: true, source: "color: #123456" },
				{ id: "b", name: "Blue prose", region: "message-text", enabled: true, source: "color: #654321" },
			];
			localStorage.setItem("sandcastle.globalSnippets", JSON.stringify(snippets));
			history.replaceState(null, "", "#/settings/theme");
			render(App, { transport });
			const row = (await screen.findByText("CSS 스니펫")).closest<HTMLElement>(".row")!;
			expect(screen.queryByRole("switch", { name: "외부 미디어 허용" })).toBeNull();
			expect(within(row).queryByRole("switch")).toBeNull();
			expect(within(row).getByText("2개")).toBeInTheDocument();
			await fireEvent.click(within(row).getByRole("button", { name: "CSS 스니펫 관리" }));
			const manager = within(await screen.findByRole("dialog", { name: "CSS 스니펫" }));
			await fireEvent.click(manager.getByRole("switch", { name: "Blue prose" }));
			await fireEvent.click(manager.getAllByRole("button", { name: "편집" })[1]);
			await fireEvent.click(manager.getByRole("button", { name: "위로 이동" }));
			await fireEvent.click(manager.getByRole("button", { name: "스니펫 적용" }));
			const sheet = document.getElementById("global-snippets")!;
			expect(sheet.textContent).toContain("color:#123456");
			expect(sheet.textContent).not.toContain("color:#654321");
			expect(JSON.parse(localStorage.getItem("sandcastle.globalSnippets")!)).toEqual([{ ...snippets[1], enabled: false }, snippets[0]]);
			await fireEvent.click(manager.getByRole("button", { name: "삭제" }));
			await fireEvent.click(manager.getByRole("button", { name: "스니펫 적용" }));
			expect(within(row).getByText("1개")).toBeInTheDocument();
		});

		it("사용자 테마 없이 추가한 스니펫은 기본으로 켜지고 검증 후 적용된다", async () => {
			const transport = createMockTransport();
			history.replaceState(null, "", "#/settings/theme");
			render(App, { transport });
			await fireEvent.click(await screen.findByRole("button", { name: "CSS 스니펫 관리" }));
			await fireEvent.click(await screen.findByRole("button", { name: "새 스니펫" }));
			expect(screen.getByRole("switch", { name: "새 스니펫" })).toBeChecked();
			const source = screen.getByRole("textbox", { name: "CSS 선언" });
			const apply = screen.getByRole("button", { name: "스니펫 적용" });
			await fireEvent.input(source, { target: { value: "color: #123456; background-image: url(https://example.com)" } });
			expect(apply).toBeDisabled();
			await fireEvent.input(source, { target: { value: "color: #123456" } });
			expect(apply).toBeEnabled();
			const sheet = document.getElementById("global-snippets")!;
			expect(sheet.textContent).toBe("");
			await fireEvent.click(apply);
			expect(sheet.textContent).toBe(':root[data-custom-snippets] [data-part="messages"] [data-part="message-name"]{color:#123456}');
			expect(document.documentElement).toHaveAttribute("data-custom-snippets");
		});
		it("테마 파일을 가져오고, 다른 파일이면 알린다", async () => {
			const { mine } = await gallery();
			const bring = async (text: string) => {
				vi.spyOn(HTMLInputElement.prototype, "click").mockImplementationOnce(function (this: HTMLInputElement) {
					Object.defineProperty(this, "files", { value: [new File([text], "sea.json")] });
					this.onchange?.(new Event("change"));
				});
				await fireEvent.click(screen.getByRole("button", { name: "파일에서 가져오기…" }));
			};
			await bring('{"prompts":[]}');
			expect(await screen.findByRole("alert")).toHaveTextContent("테마 파일이 아닙니다");
			expect(await mine()).toEqual([]);
			await bring('{"light":{"bg-main":"#123456"},"dark":{}}');
			expect(await screen.findByRole("radio", { name: "sea" })).toBeInTheDocument();
		});
	});

	it("일코 모드를 켜면 고른 테마로 바뀌고, 끄면 쓰던 테마로 돌아온다", async () => {
		history.replaceState(null, "", "#/settings/theme");
		const transport = createMockTransport();
		await transport.commands.libraryUpsertV1({ id: "t-work", kind: "theme", name: "업무", scope: "global", enabled: true, sortOrder: 0, dataJson: JSON.stringify({ light: {}, dark: {} }) });
		render(App, { transport });
		const mode = await screen.findByRole("switch", { name: "일코 모드" });
		const root = document.documentElement;
		await fireEvent.click(mode);
		await waitFor(() => expect(root.dataset.theme).toBe("kakao"));
		expect(root).toHaveAttribute("data-bubbles");
		expect((await transport.commands.notifyGetSettingsV1()).disguiseMode).toBe(true);
		await fireEvent.input(screen.getByRole("textbox", { name: "알림 제목" }), { target: { value: "메모" } });
		await fireEvent.change(screen.getByRole("textbox", { name: "알림 제목" }));
		await waitFor(async () => expect((await transport.commands.notifyGetSettingsV1()).disguiseTitle).toBe("메모"));
		await fireEvent.click(screen.getByRole("button", { name: /^일코 모드 테마: / }));
		await fireEvent.click(document.querySelector<HTMLElement>('[role=option]:has([data-theme^="t-work"])')!);
		await waitFor(() => expect(root.dataset.theme).toBe("t-work"));
		expect(root).not.toHaveAttribute("data-bubbles");
		await fireEvent.click(mode);
		await waitFor(() => expect(root.dataset.theme).toBe("butter"));
		expect((await transport.commands.appSettingsGetV1()).theme).toBe("butter");
	});

	it("설정에서 정한 글자 크기는 모든 이야기의 기본이 된다", async () => {
		history.replaceState(null, "", "#/settings/theme");
		const transport = createMockTransport();
		render(App, { transport });
		await fireEvent.input(await screen.findByRole("slider", { name: "글자 크기 (%)" }), { target: { value: "120" } });
		await waitFor(async () => expect((await transport.commands.appSettingsGetV1()).textLook.size).toBe(120), { timeout: 2000 });
		expect(document.documentElement.style.getPropertyValue("--text-story")).toContain("var(--font-16) * 1.2");
		// The font of the text is one of the fonts, not a second choice beside them.
		expect(screen.queryByRole("radiogroup", { name: "글꼴" })).toBeNull();
		await fireEvent.click(screen.getByRole("button", { name: /^이야기 본문:/ }));
		await fireEvent.click(screen.getByRole("option", { name: "명조" }));
		await waitFor(() => expect(document.documentElement.style.getPropertyValue("--font-story")).toBe("var(--font-serif)"));
		expect((await transport.commands.appSettingsGetV1()).textLook).toMatchObject({ size: 120, serif: true });
		await fireEvent.click(screen.getByRole("button", { name: "이야기 본문: 명조" }));
		await fireEvent.click(screen.getByRole("option", { name: "테마 글꼴" }));
		await waitFor(() => expect(document.documentElement.style.getPropertyValue("--font-story")).toBe(""));
	});

	it("프롬프트 설정에서 프리셋을 만들고 고치고 지운다", async () => {
		history.replaceState(null, "", "#/settings/presets");
		const transport = createMockTransport();
		render(App, { transport });
		const names = async () => (await transport.commands.libraryListV1("preset", false)).map(i => i.name);
		const before = await names();
		await screen.findByRole("heading", { level: 2, name: "프리셋" });
		expect(screen.queryByRole("button", { name: "카드로 보기" })).toBeNull();
		await fireEvent.click(screen.getByRole("button", { name: "항목 추가" }));
		expect(await screen.findByRole("menuitem", { name: "파일에서 가져오기…" })).toBeInTheDocument();
		await fireEvent.click(screen.getByRole("menuitem", { name: "새로 만들기" }));
		await screen.findByRole("heading", { level: 2, name: "새 프리셋" });
		expect(location.hash).toMatch(/^#\/settings\/presets\/./);
		await fireEvent.click(screen.getByRole("button", { name: "새 프리셋 메뉴" }));
		await fireEvent.click(await screen.findByRole("menuitem", { name: "삭제…" }));
		await fireEvent.click(within(await asked()).getByRole("button", { name: "삭제" }));
		await waitFor(async () => expect(await names()).toEqual(before));
		await screen.findByRole("heading", { level: 2, name: "프리셋" });
		await waitFor(() => expect(location.hash).toBe("#/settings/presets"));
	});

	it("라이브러리에서 저장된 이미지를 쓰는 곳별로 본다", async () => {
		history.replaceState(null, "", "#/library");
		const transport = createMockTransport();
		const { sha256 } = await transport.commands.blobPutV1({ mimeType: "image/png", dataB64: "iVBORw0KGgo=" });
		await transport.commands.personSetAssetsV1({ targetId: "person-yuna", avatarBlobSha256: sha256, backgroundBlobSha256: null, expressions: [] });
		render(App, { transport });
		await fireEvent.click(await screen.findByRole("tab", { name: "이미지" }));
		const folders = async () => within(await screen.findByRole("list", { name: "이미지" })).getAllByRole("listitem");
		expect((await folders()).map(f => f.textContent?.trim())).toEqual(["캐릭터1", expect.stringMatching(/^대화와 기타\d+$/)]);
		await fireEvent.click(screen.getByRole("button", { name: "필터와 정렬" }));
		await fireEvent.click(within(screen.getByRole("dialog", { name: "필터와 정렬" })).getByRole("button", { name: /^필터/ }));
		await fireEvent.click(screen.getByRole("radio", { name: "인물" }));
		await waitFor(async () => expect(await folders()).toHaveLength(1));
		await fireEvent.click(screen.getByRole("button", { name: "필터와 정렬" }));
		await fireEvent.click(screen.getByRole("button", { name: /^캐릭터/ }));
		await fireEvent.click(screen.getByRole("button", { name: /^Yuna/ }));
		expect(within(await screen.findByRole("list", { name: "Yuna" })).getAllByRole("listitem")).toHaveLength(1);
		// One that someone wears is deleted together with its place there.
		await fireEvent.click(screen.getByRole("button", { name: /^Yuna.*(크게|열기|보기)/ }));
		const viewer = within(await screen.findByRole("dialog", { name: "Yuna" }));
		expect(viewer.queryByRole("button", { name: "삭제" })).toBeNull();
		await fireEvent.click(viewer.getByRole("button", { name: "이미지 메뉴" }));
		await fireEvent.click(await screen.findByRole("menuitem", { name: "삭제" }));
		const sure = within(await screen.findByRole("dialog", { name: "이미지를 삭제할까요?" }));
		expect(sure.getByText(/^Yuna에서 쓰고 있습니다/)).toBeInTheDocument();
		await fireEvent.click(sure.getByRole("button", { name: "삭제" }));
		await waitFor(async () => expect((await transport.commands.blobListImagesV1()).map(b => b.sha256)).not.toContain(sha256));
		expect(JSON.stringify((await transport.commands.storyListPeopleV1(false)).find(p => p.id === "person-yuna"))).not.toContain(sha256);
		// Nobody wears a picture any more, so there is no folder of people left.
		expect(await screen.findByText("검색 결과가 없습니다.")).toBeInTheDocument();
		await fireEvent.click(screen.getByRole("button", { name: "폴더 검색" }));
		await fireEvent.input(screen.getByRole("searchbox", { name: "폴더 검색" }), { target: { value: "없는 말" } });
		expect(await screen.findByText("검색 결과가 없습니다.")).toBeInTheDocument();
	});

	describe("명령어와 빠른 답장", () => {
		async function open(prepare?: (commands: ReturnType<typeof createMockTransport>["commands"]) => Promise<unknown>) {
			history.replaceState(null, "", "#/story/story-root");
			const transport = createMockTransport();
			await transport.commands.storyAddCastMemberV1("story-root", "person-yuna");
			await prepare?.(transport.commands);
			render(App, { transport });
			await nav();
			const main = within(screen.getByRole("main"));
			const field = await main.findByRole("textbox", { name: "다음에 무슨 일이 일어날까요?" });
			await main.findByText(/meet at the bookstore/);
			const run = async (text: string) => {
				await fireEvent.input(field, { target: { value: text } });
				await fireEvent.submit(field.closest("form")!);
			};
			return { transport, main, field, run };
		}
		it("/를 치면 명령어가 나오고, 고르면 채워진다", async () => {
			const { main, field } = await open();
			await fireEvent.input(field, { target: { value: "/" } });
			const list = within(await main.findByRole("listbox", { name: "명령어" }));
			expect(list.getAllByRole("option").length).toBeGreaterThan(15);
			await fireEvent.input(field, { target: { value: "/se" } });
			await waitFor(() => expect(list.getAllByRole("option").map(o => o.querySelector("b")!.textContent)).toEqual(["send", "sendas", "search", "setvar"]));
			await fireEvent.keyDown(field, { key: "ArrowDown" });
			await fireEvent.keyDown(field, { key: "Enter" });
			expect(field).toHaveValue("/sendas ");
			expect(main.queryByRole("listbox")).toBeNull();
		});
		it("명령어는 답을 부르지 않고 글을 넣고, 이어서 실행되고, 변수는 이야기에 남는다", async () => {
			const { transport, main, field, run } = await open();
			const start = vi.spyOn(transport.commands, "generateStartV1");
			await run("/setvar key=비 갰다 | /sendas name=yuna 비가 {{getvar::비}}.");
			expect(await main.findByText("비가 갰다.")).toBeInTheDocument();
			expect(field).toHaveValue("");
			await waitFor(async () => expect((await transport.commands.storyVariablesV1("story-root", null, null)).variables).toMatchObject([{ key: "비", valueJson: '"갰다"' }]));
			await run("/gen 날씨 한 줄");
			await waitFor(() => expect(field).toHaveValue("부탁한 글: 날씨 한 줄"));
			await run("/input 어디로 갈까? | /sys {{pipe}}에 도착했다.");
			const ask = within(await screen.findByRole("dialog", { name: "어디로 갈까?" }));
			await fireEvent.input(ask.getByRole("textbox"), { target: { value: "항구" } });
			await fireEvent.click(ask.getByRole("button", { name: "확인" }));
			expect(await main.findByText("항구에 도착했다.")).toBeInTheDocument();
			expect(start).not.toHaveBeenCalled();
			await run("/nope");
			expect(await screen.findByRole("alert")).toHaveTextContent("/nope: 없는 명령어입니다.");
		});
		it("빠른 답장은 번개 버튼에 모여 있고, 글은 넣고 명령어는 실행한다", async () => {
			const { main, field } = await open(c => c.libraryUpsertV1({ kind: "quick_reply", name: "자주", scope: "global", scopeId: null, enabled: true, sortOrder: 0, dataJson: JSON.stringify({ name: "자주", entries: [{ label: "인사", message: "안녕?", title: "" }, { label: "해 질 녘", message: "/sys 해가 진다.", title: "" }] }) }));
			const press = async (name: RegExp) => {
				await fireEvent.click(await main.findByRole("button", { name: "빠른 답장" }));
				await fireEvent.click(main.getByRole("menuitem", { name }));
			};
			await press(/^인사/);
			expect(field).toHaveValue("안녕?");
			await press(/^해 질 녘/);
			expect(await main.findByText("해가 진다.")).toBeInTheDocument();
			expect(field).toHaveValue("안녕?");
		});
	});

	describe("일상 폰", () => {
		async function open(transport = createMockTransport()) {
			history.replaceState(null, "", "#/phone");
			render(App, { transport });
			await nav();
			const main = within(screen.getByRole("main"));
			const press = async (name: string | RegExp, where = main) => fireEvent.click(await where.findByRole("button", { name }));
			return { transport, main, press };
		}
		it("이야기 없이 아무에게나 문자하고, 거기서 이야기를 시작하면 그 사람과 나눈 것만 따라온다", async () => {
			const { transport, main, press } = await open();
			await press("연락처");
			await fireEvent.click((await main.findAllByRole("button", { name: "연락처 추가" }))[0]);
			const contacts = within(await screen.findByRole("dialog", { name: "연락처 추가" }));
			for (const name of [/Yuna/, /Minji/]) await fireEvent.click(contacts.getByRole("checkbox", { name }));
			await press("2명 추가", contacts as never);
			await press("홈으로");
			const write = async (who: RegExp, text: string) => {
				await press("연락처");
				await press(who);
				await press("대화하기");
				await fireEvent.input(await main.findByRole("textbox", { name: "문자" }), { target: { value: text } });
				await press("문자 보내기");
				await main.findByText(text);
				await waitFor(() => expect(main.getByRole("button", { name: "문자 보내기" })).toBeInTheDocument(), { timeout: 8000 });
			};
			await write(/^Yuna/, "유나에게만 하는 말");
			await press("홈으로");
			await write(/^Minji/, "주말에 뭐 해?");
			const daily = (await transport.commands.storyListV1(false)).find(s => s.id === "daily-person-me")!;
			expect(daily.clock.driver).toBe("realtime");
			expect(within(await nav()).queryByRole("link", { name: "일상 폰" })).toBeNull();
			await press("추가");
			await press("만나서 이야기 시작");
			const ask = within(await screen.findByRole("dialog", { name: "만나서 이야기 시작" }));
			await fireEvent.input(ask.getByRole("textbox", { name: "장소" }), { target: { value: "한강" } });
			await press("이야기 시작", ask as never);
			expect(await screen.findByRole("heading", { level: 1, name: "한강" })).toBeInTheDocument();
			expect(await main.findByText("한강에서 만났다.")).toBeInTheDocument();
			expect(main.getByRole("button", { name: /^Minji.*문자 \d건을 나눴다/ })).toBeInTheDocument();
			expect(main.queryByText(/Yuna/)).toBeNull();
			const made = (await transport.commands.storyListV1(false)).find(s => s.title === "한강")!;
			expect((await transport.commands.storyListCastV1(made.id)).map(c => c.personId)).not.toContain("person-yuna");
			await fireEvent.click(within(await nav()).getByRole("link", { name: "대화" }));
			expect(await main.findByRole("link", { name: /한강/ })).toBeInTheDocument();
			expect(main.queryByRole("link", { name: /일상 폰/ })).toBeNull();
		}, 20_000);
		it("연락처에는 더한 사람만 있고, 빼도 나눈 대화는 남는다", async () => {
			const { main, press } = await open();
			await press("연락처");
			expect(await main.findByText("연락처가 비어 있습니다.")).toBeInTheDocument();
			await press("연락처 추가", within(main.getByText("연락처가 비어 있습니다.").parentElement!) as never);
			const ask = within(await screen.findByRole("dialog", { name: "연락처 추가" }));
			await fireEvent.input(ask.getByRole("searchbox"), { target: { value: "min" } });
			expect(ask.queryByRole("checkbox", { name: /Yuna/ })).toBeNull();
			await fireEvent.click(ask.getByRole("checkbox", { name: /Minji/ }));
			await press("1명 추가", ask as never);
			await press(/^Minji/);
			await press("대화하기");
			await fireEvent.input(await main.findByRole("textbox", { name: "문자" }), { target: { value: "안녕" } });
			await press("문자 보내기");
			await main.findByText("안녕");
			await waitFor(() => expect(main.getByRole("button", { name: "문자 보내기" })).toBeInTheDocument(), { timeout: 8000 });
			await press("홈으로");
			await press("폰 설정");
			await press("Minji, 연락처에서 빼기");
			expect(await main.findByText("연락처가 비어 있습니다.")).toBeInTheDocument();
			await press("홈으로");
			await press(/^문자/);
			expect(await main.findByRole("button", { name: /^Minji/ })).toBeInTheDocument();
		}, 20_000);
		it("프로필을 고치고, 누르면 한 번 AI가 글만 꾸민다", async () => {
			const { transport, main, press } = await open();
			const decorate = vi.spyOn(transport.commands, "phoneProfileGenerateV1");
			await press("연락처");
			await press(/^나|Me/);
			expect(main.queryByRole("button", { name: "대화하기" })).toBeNull();
			await press("프로필 편집");
			const form = within(await screen.findByRole("dialog", { name: "프로필 편집" }));
			await fireEvent.input(form.getByRole("textbox", { name: "프로필 음악" }), { target: { value: "봄날" } });
			await press("저장", form as never);
			expect(await main.findByText("봄날")).toBeInTheDocument();
			await press("AI로 꾸미기");
			expect(await main.findByText("비 오는 날이 좋아")).toBeInTheDocument();
			expect(main.getByText("Rain")).toBeInTheDocument();
			expect(decorate).toHaveBeenCalledTimes(1);
			const me = (await transport.commands.storyListPeopleV1(false)).find(p => p.id === "person-me")!;
			expect(JSON.parse(me.metaJson).phoneProfile).toMatchObject({ status: "비 오는 날이 좋아", song: { title: "Rain", artist: "" }, cover: null });
		});
		it("폰 설정에서 모양을 바꾸고, 페르소나의 대화방을 한꺼번에 지운다", async () => {
			const transport = createMockTransport();
			const c = transport.commands;
			await c.storyCreateV1({ id: "daily-person-me", title: "폰", personaId: "person-me", clockDriver: "realtime", initialClockAtMs: "0", metaJson: JSON.stringify({ daily: true }) });
			for (const id of ["person-minji", "person-yuna"]) {
				await c.storyAddCastMemberV1("daily-person-me", id);
				const { channel } = await c.surfaceUpsertThreadV1({ storyId: "daily-person-me", channel: "dm:new", surfaceKind: "dm", title: id === "person-yuna" ? "Yuna" : "Minji", participantIds: ["person-me", id], muted: false });
				await c.storyAppendEventV1({ storyId: "daily-person-me", channel, kind: "user", actorId: "person-me", audienceIds: ["person-me", id], body: "안녕" });
			}
			const clear = vi.spyOn(c, "threadClearV1");
			const { main, press } = await open(transport);
			await press("폰 설정");
			await fireEvent.click(await main.findByRole("radio", { name: "다크" }));
			await waitFor(() => expect(main.getByRole("region", { name: "디자인" }).closest("[data-theme]")).toHaveAttribute("data-theme", "butter-dark"));
			await press(/연락처 2 · 대화방 2 · 문자 2/);
			for (const name of ["Minji", "Yuna"]) await fireEvent.click(await main.findByRole("checkbox", { name: `${name} 선택` }));
			await press("대화방 삭제");
			await press("삭제", within(await screen.findByRole("dialog", { name: "대화방 2개를 삭제할까요?" })) as never);
			expect(await main.findByText("대화방이 없습니다.")).toBeInTheDocument();
			expect(clear).toHaveBeenCalledTimes(1);
			expect((await c.storyTimelinePageV1({ storyId: "daily-person-me", limit: 9 })).events).toHaveLength(0);
		});
		it("이야기에서 있었던 일을 알려 주면 일상 폰의 기억이 된다", async () => {
			history.replaceState(null, "", "#/story/story-root");
			const transport = createMockTransport();
			await transport.commands.storyAddCastMemberV1("story-root", "person-yuna");
			render(App, { transport });
			await nav();
			const main = within(screen.getByRole("main"));
			await aboutStory("일상에 알려 주기");
			const ask = within(await screen.findByRole("dialog", { name: "일상에 알려 주기" }));
			await fireEvent.click(await ask.findByRole("button", { name: /^AI로 작성/ }));
			await waitFor(() => expect(ask.getByRole("textbox")).toHaveValue("둘은 서점에서 만나기로 했다."));
			await fireEvent.click(ask.getByRole("button", { name: "알려 주기" }));
			await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
			const { worldFacts } = await transport.commands.memoryListV1({ storyId: "daily-person-me", viewerIds: ["person-yuna"], groupSecretFilter: false, includeInactive: false });
			expect(worldFacts).toMatchObject([{ factKey: "story:story-root", title: "Bookstore Saturday", detail: "둘은 서점에서 만나기로 했다.", pinned: true }]);
			await fireEvent.click(within(await nav()).getByRole("link", { name: "폰" }));
			await fireEvent.click(await main.findByRole("button", { name: "기억" }));
			expect(await main.findByText(/Bookstore Saturday/)).toBeInTheDocument();
		});
	});

	it("홈과 폰 메뉴에 새 문자가 보이고, 오늘 일정은 오늘 것만 때 순서로 나온다. 누르면 그 대화방이 열린다", async () => {
		const transport = createMockTransport();
		const c = transport.commands;
		await c.storyCreateV1({ id: "daily-person-me", title: "폰", personaId: "person-me", clockDriver: "realtime", initialClockAtMs: "0", metaJson: JSON.stringify({ daily: true }) });
		await c.storyAddCastMemberV1("daily-person-me", "person-yuna");
		const { channel } = await c.surfaceUpsertThreadV1({ storyId: "daily-person-me", channel: "dm:new", surfaceKind: "dm", title: "Yuna", participantIds: ["person-me", "person-yuna"], muted: false });
		await c.storyAppendEventV1({ storyId: "daily-person-me", channel, kind: "assistant", actorId: "person-yuna", audienceIds: ["person-me", "person-yuna"], body: "천천히 와요" });
		const today = 1 << ((new Date().getDay() + 6) % 7);
		const plan = (id: string, label: string, startMinute: number, weekdayMask: number, status: "busy" | "sleep" = "busy") => ({ id, storyId: "daily-person-me", personId: "person-yuna", weekdayMask, startMinute, endMinute: startMinute + 60, status, place: "", label });
		vi.spyOn(c, "scheduleListRoutinesV1").mockResolvedValue([plan("a", "문 닫기", 1200, today), plan("b", "문 열기", 540, 127), plan("c", "내일 일", 600, 127 ^ today), plan("d", "잠", 0, 127, "sleep")] as never);
		render(App, { transport });
		const menu = within(await nav());
		await waitFor(() => expect(menu.getByRole("link", { name: /^폰/ })).toHaveTextContent("폰1"));
		const main = within(screen.getByRole("main"));
		const plans = within(main.getByRole("region", { name: "오늘 일정" }));
		await waitFor(() => expect(plans.getAllByRole("listitem").map(li => li.textContent)).toEqual(["09:00문 열기Yuna", "20:00문 닫기Yuna"]));
		await fireEvent.click(within(main.getByRole("region", { name: "새 문자" })).getByRole("button", { name: /천천히 와요/ }));
		expect(location.hash).toBe("#/phone");
		expect(await main.findByRole("textbox", { name: "문자" })).toBeInTheDocument();
	});

	it("즐겨찾는 인물과 읽던 이야기가 홈에 나온다", async () => {
		history.replaceState(null, "", "#/characters/person-yuna");
		render(App, { transport: createMockTransport() });
		await fireEvent.click(await screen.findByRole("button", { name: "즐겨찾기" }));
		await screen.findByRole("button", { name: "즐겨찾기 해제" });
		await fireEvent.click(within(await nav()).getByRole("link", { name: "홈" }));
		const main = within(screen.getByRole("main"));
		expect(await main.findByRole("link", { name: /Yuna/ })).toHaveAttribute("href", "#/characters/person-yuna");
		expect(within(main.getByRole("region", { name: "이어 읽기" })).getByRole("link", { name: "Bookstore Saturday 이어 가기" })).toHaveAttribute("href", "#/story/story-root");
	});

	describe("데이터와 동기화", () => {
		async function open(hash: string, prepare?: (t: ReturnType<typeof createMockTransport>) => void) {
			history.replaceState(null, "", hash);
			const transport = createMockTransport();
			prepare?.(transport);
			render(App, { transport });
			await screen.findByRole("heading", { level: 2, name: /^(데이터|동기화)$/ });
			const press = async (name: string) => fireEvent.click(await screen.findByRole("button", { name }));
			return { transport, press };
		}

		it("휴지통에서 되살리고, 영구 삭제는 한 번 묻는다", async () => {
			let things = ["story", "person"].map(kind => ({ entityKind: kind as "story" | "person", id: kind, label: kind === "story" ? "지운 이야기" : "지운 인물", deletedAtMs: "1", purgeAfterMs: "2", expired: false }));
			const { transport, press } = await open("#/settings/data", ({ commands }) => {
				vi.spyOn(commands, "trashListV1").mockImplementation(async () => things);
				vi.spyOn(commands, "trashRestoreV1").mockImplementation(async (_, id) => ((things = things.filter(x => x.id !== id)), null));
			});
			const purge = vi.spyOn(transport.commands, "trashPurgeV1");
			expect(screen.queryByText("지운 이야기")).toBeNull();
			await press("휴지통 관리");
			await press("지운 이야기 복원");
			await waitFor(() => expect(screen.queryByText("지운 이야기")).toBeNull());
			await press("지운 인물 영구 삭제");
			expect(purge).not.toHaveBeenCalled();
			await fireEvent.click(within(await asked()).getByRole("button", { name: "삭제" }));
			await waitFor(() => expect(purge).toHaveBeenCalledWith({ scope: "items", items: [{ entityKind: "person", id: "person" }] }, expect.any(String), expect.any(String)));
		});

		it("휴지통의 복원·영구 삭제는 목록을 읽었을 때의 세대로만 한다", async () => {
			let generation = "1";
			let lists = 0;
			let things = ["story", "person"].map(kind => ({ entityKind: kind as "story" | "person", id: kind, label: kind === "story" ? "지운 이야기" : "지운 인물", deletedAtMs: "1", purgeAfterMs: "2", expired: false }));
			const { transport, press } = await open("#/settings/data", ({ commands }) => {
				const read = commands.storyListV1.bind(commands);
				vi.spyOn(commands, "storyListV1").mockImplementation(async deleted => (await read(deleted)).map(s => ({ ...s, restoreGeneration: generation })));
				vi.spyOn(commands, "trashListV1").mockImplementation(async () => {
					if (++lists > 1) throw { code: "INTERNAL", message: "offline", retryable: true };
					return things;
				});
				vi.spyOn(commands, "trashRestoreV1").mockImplementation(async (_, id) => ((things = things.filter(x => x.id !== id)), null));
			});
			const restore = vi.spyOn(transport.commands, "trashRestoreV1");
			const purge = vi.spyOn(transport.commands, "trashPurgeV1").mockResolvedValue({ purgedStories: 0, purgedPeople: 1, purgedLibraryItems: 0, scrubbedReferencedPeople: 0, skipped: 0 });
			await press("휴지통 관리");
			await screen.findByText("지운 이야기");
			generation = "2";
			await press("지운 이야기 복원");
			await waitFor(() => expect(lists).toBe(2));
			expect(restore).toHaveBeenCalledWith("story", "story", "1", "1");
			await press("지운 인물 영구 삭제");
			await fireEvent.click(within(await asked()).getByRole("button", { name: "삭제" }));
			await waitFor(() => expect(purge).toHaveBeenCalledWith({ scope: "items", items: [{ entityKind: "person", id: "person" }] }, "1", "1"));
		});

		it("영구 삭제 확인창은 복원 세대가 바뀌면 닫히고 새 세대로 삭제하지 않는다", async () => {
			let generation = "1";
			let restored!: () => void;
			let things = ["story", "person"].map(kind => ({ entityKind: kind as "story" | "person", id: kind, label: kind === "story" ? "지운 이야기" : "지운 인물", deletedAtMs: "1", purgeAfterMs: "2", expired: false }));
			const { transport, press } = await open("#/settings/data", ({ commands }) => {
				const read = commands.storyListV1.bind(commands);
				vi.spyOn(commands, "storyListV1").mockImplementation(async deleted => (await read(deleted)).map(s => ({ ...s, restoreGeneration: generation })));
				vi.spyOn(commands, "trashListV1").mockImplementation(async () => things);
				vi.spyOn(commands, "trashRestoreV1").mockImplementation((_, id) => new Promise(done => (restored = () => ((things = things.filter(x => x.id !== id)), done(null)))));
			});
			const purge = vi.spyOn(transport.commands, "trashPurgeV1").mockResolvedValue({ purgedStories: 0, purgedPeople: 1, purgedLibraryItems: 0, scrubbedReferencedPeople: 0, skipped: 0 });
			await press("휴지통 관리");
			await screen.findByText("지운 이야기");
			await press("지운 이야기 복원");
			await waitFor(() => expect(restored).toBeTypeOf("function"));
			await press("지운 인물 영구 삭제");
			const dialog = await asked();
			const confirm = within(dialog).getByRole("button", { name: "삭제" });
			generation = "2";
			restored();
			await answered();
			await fireEvent.click(confirm);
			expect(purge).not.toHaveBeenCalled();
		});

		it("갈라진 이야기에서 이 기기 것은 원래 자리가 아니라 가지에 있을 수 있다", async () => {
			for (const originalIsTheirs of [false, true]) {
				const { transport, press } = await open("#/settings/sync", ({ commands }) => {
					vi.spyOn(commands, "syncGetStatusV1").mockResolvedValue({ deviceId: "d", targetKind: "folder", folderPath: "D:/Sync", driveClientId: null, driveAccountHint: null, hasPassphrase: true, hasDriveToken: false, keyFingerprint: null, lastSyncAtMs: "1", lastSyncStatus: "completed", lastSyncError: null, localBlobCount: 0, unresolvedConflictCount: 1 });
					vi.spyOn(commands, "syncListConflictsV1").mockResolvedValue([{ id: "c", syncRunId: "r", kind: "auto_fork", storyId: "story-root", forkStoryId: "syncfork-1", forkSeq: "2", remoteDeviceId: "pc", eventUid: "e", originalIsTheirs, detailsJson: "{}", resolved: false, resolvedAt: null, createdAt: "1" }]);
				});
				const settled = vi.spyOn(transport.commands, "syncResolveConflictV1").mockResolvedValue({} as never);
				await press("이 기기 것만 유지");
				await press("다른 기기 것만 유지");
				const kept = settled.mock.calls.map(([{ action }]) => action);
				const [original, branch] = ["keep_original_soft_delete_fork", "keep_fork_soft_delete_original"];
				expect(kept).toEqual(originalIsTheirs ? [branch, original] : [original, branch]);
				cleanup();
			}
		});

		it("모두 지우기는 낱말을 적어야 눌린다", async () => {
			const { transport, press } = await open("#/settings/data");
			const reset = vi.spyOn(transport.commands, "dataResetAllV1").mockResolvedValue({ restarting: true });
			await press("모든 데이터 삭제");
			const ask = within(await asked());
			expect(ask.getByRole("button", { name: "모든 데이터 삭제" })).toBeDisabled();
			await fireEvent.input(ask.getByRole("textbox"), { target: { value: "삭제" } });
			await fireEvent.click(ask.getByRole("button", { name: "모든 데이터 삭제" }));
			await waitFor(() => expect(reset).toHaveBeenCalledWith(true));
		});

		it("백업을 파일로 내보낸다", async () => {
			const { transport, press } = await open("#/settings/data");
			const written = vi.spyOn(transport.commands, "backupExportV1");
			const link = vi.spyOn(HTMLAnchorElement.prototype, "click").mockImplementation(() => {});
			URL.createObjectURL ??= () => "blob:file";
			await press("파일로 저장");
			const ask = within(await screen.findByRole("dialog", { name: "암호를 사용할까요?" }));
			expect(written).not.toHaveBeenCalled();
			expect(ask.getByRole("button", { name: "암호로 저장" })).toBeDisabled();
			await fireEvent.click(ask.getByRole("button", { name: "암호 없이 저장" }));
			await waitFor(() => expect(link).toHaveBeenCalledOnce());
			expect(written.mock.calls[0][0]).toMatchObject({ passphrase: null });
			await answered();
			await press("파일로 저장");
			const again = within(await asked());
			await fireEvent.input(again.getByLabelText("암호"), { target: { value: "비밀" } });
			await fireEvent.click(again.getByRole("button", { name: "암호로 저장" }));
			await waitFor(() => expect(link).toHaveBeenCalledTimes(2));
			expect(written.mock.calls[1][0]).toMatchObject({ passphrase: "비밀" });
			link.mockRestore();
		});

		it("동기화 위치는 고르는 칸이고, 암호는 버튼을 눌러 연 창에서 적는다", async () => {
			const status = { deviceId: "d", targetKind: "folder" as const, folderPath: "D:/Sync", driveClientId: null, driveAccountHint: null, hasPassphrase: false, hasDriveToken: false, keyFingerprint: null, lastSyncAtMs: null, lastSyncStatus: "never", lastSyncError: null, localBlobCount: 0, unresolvedConflictCount: 0 };
			const { transport, press } = await open("#/settings/sync", ({ commands }) => {
				vi.spyOn(commands, "syncGetStatusV1").mockResolvedValue(status);
			});
			const configure = vi.spyOn(transport.commands, "syncConfigureV1").mockResolvedValue({ ...status, hasPassphrase: true });
			expect(await screen.findByRole("combobox", { name: "동기화 위치" })).toHaveValue("folder");
			expect(screen.queryByLabelText("암호")).toBeNull();
			await press("암호 사용");
			const ask = within(await screen.findByRole("dialog", { name: "암호 사용" }));
			await fireEvent.input(ask.getByLabelText("암호"), { target: { value: "비밀" } });
			await fireEvent.click(ask.getByRole("button", { name: "저장" }));
			await waitFor(() => expect(configure).toHaveBeenCalledWith(expect.objectContaining({ targetKind: "folder", passphrase: "비밀" })));
			await answered();
			expect(await screen.findByRole("button", { name: "암호 변경" })).toBeInTheDocument();
		});

		it("동기화 위치는 필요한 값을 적은 뒤에만 저장하고, 폴더는 선택으로만 바꾼다", async () => {
			const agent = vi.spyOn(navigator, "userAgent", "get").mockReturnValue("Windows");
			try {
				const { transport } = await open("#/settings/sync", ({ commands }) => {
					vi.spyOn(commands, "syncGetStatusV1").mockResolvedValue({ deviceId: "d", targetKind: "none", folderPath: null, driveClientId: null, driveAccountHint: null, hasPassphrase: false, hasDriveToken: false, keyFingerprint: null, lastSyncAtMs: null, lastSyncStatus: "never", lastSyncError: null, localBlobCount: 0, unresolvedConflictCount: 0 });
				});
				const configure = vi.spyOn(transport.commands, "syncConfigureV1");
				vi.spyOn(transport.commands, "syncPickFolderV1").mockResolvedValueOnce("D:\\Sync");
				const where = await screen.findByRole("combobox", { name: "동기화 위치" });
				await fireEvent.change(where, { target: { value: "google_drive" } });
				expect(await screen.findByRole("textbox", { name: "클라이언트 ID" })).toBeInTheDocument();
				await fireEvent.change(where, { target: { value: "folder" } });
				const path = await screen.findByRole("textbox", { name: "폴더 경로" });
				expect(path).toHaveAttribute("readonly");
				expect(screen.getByText("폴더 선택을 눌러 동기화할 폴더를 지정하세요.")).toBeInTheDocument();
				expect(screen.queryByRole("button", { name: "저장" })).toBeNull();
				expect(screen.queryByRole("button", { name: /^암호/ })).toBeNull();
				expect(configure).not.toHaveBeenCalled();
				await fireEvent.click(screen.getByRole("button", { name: "폴더 선택" }));
				await waitFor(() => expect(configure).toHaveBeenCalledWith(expect.objectContaining({ targetKind: "folder", folderPath: "D:\\Sync" })));
				expect(await screen.findByRole("button", { name: /^암호/ })).toBeInTheDocument();
			} finally {
				agent.mockRestore();
			}
		});

		it("Windows 동기화 폴더 선택은 취소해도 그대로이며, 선택하면 바로 자동 저장된다", async () => {
			const agent = vi.spyOn(navigator, "userAgent", "get").mockReturnValue("Windows");
			try {
				const status = { deviceId: "d", targetKind: "folder" as const, folderPath: "D:/Old", driveClientId: null, driveAccountHint: null, hasPassphrase: false, hasDriveToken: false, keyFingerprint: null, lastSyncAtMs: null, lastSyncStatus: "never", lastSyncError: null, localBlobCount: 0, unresolvedConflictCount: 0 };
				const { transport } = await open("#/settings/sync", ({ commands }) => {
					vi.spyOn(commands, "syncGetStatusV1").mockResolvedValue(status);
				});
				const configure = vi.spyOn(transport.commands, "syncConfigureV1").mockResolvedValue({ ...status, folderPath: "D:/New" });
				const pick = vi.spyOn(transport.commands, "syncPickFolderV1").mockResolvedValueOnce(null).mockResolvedValueOnce("D:/New");
				const field = await screen.findByRole("textbox", { name: "폴더 경로" });
				expect(field).toHaveAttribute("readonly");
				const browse = screen.getByRole("button", { name: "폴더 선택" });
				await fireEvent.click(browse);
				await waitFor(() => expect(browse).toBeEnabled());
				expect(field).toHaveValue("D:/Old");
				expect(configure).not.toHaveBeenCalled();
				await fireEvent.click(browse);
				await waitFor(() => expect(configure).toHaveBeenCalledWith(expect.objectContaining({ targetKind: "folder", folderPath: "D:/New" })));
				expect(field).toHaveValue("D:/New");
				expect(pick).toHaveBeenCalledTimes(2);
			} finally {
				agent.mockRestore();
			}
		});

		it("같은 Wi-Fi의 PC를 고르면 그 PC의 메일박스 키로 LAN 동기화 위치를 저장한다", async () => {
			const host = (id: string, name: string, role: "chat" | "manage" | "transfer_only") => ({ hostId: id, hostName: name, addresses: ["192.168.0.50"], port: 37912, spkiSha256Hex: "a".repeat(64), role, pairedAtMs: "1", lastConnectedMs: "1" });
			const { transport } = await open("#/settings/sync", ({ commands }) => {
				vi.spyOn(commands, "deviceLinkStatusV1").mockResolvedValue({ running: false, hostName: "Phone", interfaces: [], lastBindAddrs: [], fixedPort: 37912, fixedViewPort: 37913, defaultRole: "chat", spkiSha256: null, peers: [], pendingBrowser: null, hosts: [host("chat-only", "Chat PC", "chat"), host("studio", "Studio PC", "manage")] });
			});
			const info = vi.spyOn(transport.commands, "deviceLinkLanSyncInfoV1").mockResolvedValue({ mailboxId: "box-1", hostSpkiSha256: "a".repeat(64), targetKey: `lan_peer:${"a".repeat(64)}:box-1` });
			const configure = vi.spyOn(transport.commands, "syncConfigureV1");
			await fireEvent.change(await screen.findByRole("combobox", { name: "동기화 위치" }), { target: { value: "lan_peer" } });
			const pick = await screen.findByRole("combobox", { name: "동기화할 PC" });
			expect(within(pick).queryByText(/Chat PC/)).toBeNull();
			expect(configure).not.toHaveBeenCalled();
			await fireEvent.change(pick, { target: { value: "studio" } });
			await waitFor(() => expect(info).toHaveBeenCalledWith("studio"));
			await waitFor(() => expect(configure).toHaveBeenCalledWith(expect.objectContaining({ targetKind: "lan_peer", lanPeerId: "studio", lanTargetKey: `lan_peer:${"a".repeat(64)}:box-1` })));
			expect(await screen.findByRole("button", { name: /^암호/ })).toBeInTheDocument();
		});

		it("다른 암호로 잠긴 위치로 바꿀 때는 그 암호를 받아 위치와 함께 한 번에 저장한다 (P1-14)", async () => {
			const host = { hostId: "studio", hostName: "Studio PC", addresses: ["192.168.0.50"], port: 37912, spkiSha256Hex: "a".repeat(64), role: "manage" as const, pairedAtMs: "1", lastConnectedMs: "1" };
			const status = { deviceId: "d", targetKind: "folder" as const, folderPath: "D:/Sync", driveClientId: null, driveAccountHint: null, hasPassphrase: true, hasDriveToken: false, keyFingerprint: null, lastSyncAtMs: null, lastSyncStatus: "never", lastSyncError: null, localBlobCount: 0, unresolvedConflictCount: 0 };
			const { transport } = await open("#/settings/sync", ({ commands }) => {
				vi.spyOn(commands, "syncGetStatusV1").mockResolvedValue(status);
				vi.spyOn(commands, "deviceLinkStatusV1").mockResolvedValue({ running: false, hostName: "Phone", interfaces: [], lastBindAddrs: [], fixedPort: 37912, fixedViewPort: 37913, defaultRole: "chat", spkiSha256: null, peers: [], pendingBrowser: null, hosts: [host] });
			});
			const key = `lan_peer:${"a".repeat(64)}:box-1`;
			vi.spyOn(transport.commands, "deviceLinkLanSyncInfoV1").mockResolvedValue({ mailboxId: "box-1", hostSpkiSha256: "a".repeat(64), targetKey: key });
			const configure = vi
				.spyOn(transport.commands, "syncConfigureV1")
				.mockRejectedValueOnce({ code: "SYNC_REKEY_NOT_SUPPORTED", message: "", retryable: false })
				.mockResolvedValueOnce({ ...status, targetKind: "lan_peer", lanPeerId: "studio", lanTargetKey: key } as never);
			await fireEvent.change(await screen.findByRole("combobox", { name: "동기화 위치" }), { target: { value: "lan_peer" } });
			await fireEvent.change(await screen.findByRole("combobox", { name: "동기화할 PC" }), { target: { value: "studio" } });
			const ask = within(await screen.findByRole("dialog", { name: "그곳의 암호로 바꾸기" }));
			expect(toasts).toHaveLength(0);
			await fireEvent.input(ask.getByLabelText("이곳의 암호"), { target: { value: "허브 암호" } });
			await fireEvent.click(ask.getByRole("button", { name: "저장" }));
			await waitFor(() => expect(configure).toHaveBeenCalledTimes(2));
			expect(configure.mock.calls[1][0]).toMatchObject({ targetKind: "lan_peer", lanPeerId: "studio", lanTargetKey: key, passphrase: "허브 암호" });
			await answered();
		});

		it("같은 LAN 종류라도 다른 PC로 바꾸면 그곳의 암호를 묻고 고른 PC를 지킨다 (P1-14)", async () => {
			const host = (hostId: string, hostName: string) => ({ hostId, hostName, addresses: ["192.168.0.50"], port: 37912, spkiSha256Hex: "a".repeat(64), role: "manage" as const, pairedAtMs: "1", lastConnectedMs: "1" });
			const [keyA, keyB] = ["box-a", "box-b"].map(box => `lan_peer:${"a".repeat(64)}:${box}`);
			const status = { deviceId: "d", targetKind: "lan_peer" as const, folderPath: null, driveClientId: null, driveAccountHint: null, lanPeerId: "pc-a", lanTargetKey: keyA, hasPassphrase: true, hasDriveToken: false, keyFingerprint: null, lastSyncAtMs: null, lastSyncStatus: "never", lastSyncError: null, localBlobCount: 0, unresolvedConflictCount: 0 };
			const { transport } = await open("#/settings/sync", ({ commands }) => {
				vi.spyOn(commands, "syncGetStatusV1").mockResolvedValue(status);
				vi.spyOn(commands, "deviceLinkStatusV1").mockResolvedValue({ running: false, hostName: "Phone", interfaces: [], lastBindAddrs: [], fixedPort: 37912, fixedViewPort: 37913, defaultRole: "chat", spkiSha256: null, peers: [], pendingBrowser: null, hosts: [host("pc-a", "PC A"), host("pc-b", "PC B")] });
			});
			vi.spyOn(transport.commands, "deviceLinkLanSyncInfoV1").mockResolvedValue({ mailboxId: "box-b", hostSpkiSha256: "a".repeat(64), targetKey: keyB });
			const configure = vi
				.spyOn(transport.commands, "syncConfigureV1")
				.mockRejectedValueOnce({ code: "SYNC_REKEY_NOT_SUPPORTED", message: "", retryable: false })
				.mockResolvedValueOnce({ ...status, lanPeerId: "pc-b", lanTargetKey: keyB } as never);
			await fireEvent.change(await screen.findByRole("combobox", { name: "동기화할 PC" }), { target: { value: "pc-b" } });
			const ask = within(await screen.findByRole("dialog", { name: "그곳의 암호로 바꾸기" }));
			expect(toasts).toHaveLength(0);
			await fireEvent.input(ask.getByLabelText("이곳의 암호"), { target: { value: "B 암호" } });
			await fireEvent.click(ask.getByRole("button", { name: "저장" }));
			await waitFor(() => expect(configure).toHaveBeenCalledTimes(2));
			expect(configure.mock.calls[1][0]).toMatchObject({ targetKind: "lan_peer", lanPeerId: "pc-b", lanTargetKey: keyB, passphrase: "B 암호" });
		});

		it("LAN 위치로 동기화하기 전에 로컬 네트워크 권한부터 확인한다 (P1-4)", async () => {
			const key = `lan_peer:${"a".repeat(64)}:box-1`;
			const { transport, press } = await open("#/settings/sync", ({ commands }) => {
				vi.spyOn(commands, "syncGetStatusV1").mockResolvedValue({ deviceId: "d", targetKind: "lan_peer", folderPath: null, driveClientId: null, driveAccountHint: null, lanPeerId: "studio", lanTargetKey: key, hasPassphrase: true, hasDriveToken: false, keyFingerprint: null, lastSyncAtMs: "1", lastSyncStatus: "completed", lastSyncError: null, localBlobCount: 0, unresolvedConflictCount: 0 });
			});
			const allow = vi.spyOn(transport.commands, "deviceLinkEnsureLocalNetworkPermissionV1").mockResolvedValueOnce({ granted: false, canAskAgain: true });
			const start = vi.spyOn(transport.commands, "syncStartV1").mockResolvedValue({} as never);
			await press("지금 동기화");
			await waitFor(() => expect(allow).toHaveBeenCalled());
			expect(start).not.toHaveBeenCalled();
			await press("지금 동기화");
			await waitFor(() => expect(start).toHaveBeenCalledTimes(1));
			expect(allow).toHaveBeenCalledTimes(2);
		});

		it("처음 동기화할 때는 이 기기가 처음인지 묻는다", async () => {
			const { transport, press } = await open("#/settings/sync", ({ commands }) => {
				vi.spyOn(commands, "syncGetStatusV1").mockResolvedValue({ deviceId: "d", targetKind: "folder", folderPath: "D:/Sync", driveClientId: null, driveAccountHint: null, hasPassphrase: true, hasDriveToken: false, keyFingerprint: null, lastSyncAtMs: null, lastSyncStatus: "never", lastSyncError: null, localBlobCount: 0, unresolvedConflictCount: 0 });
			});
			const start = vi.spyOn(transport.commands, "syncStartV1").mockResolvedValue({} as never);
			await press("지금 동기화");
			await press("없음, 이 기기가 처음");
			await waitFor(() => expect(start.mock.calls[0][0]).toMatchObject({ mode: "full", allowInitializeRemote: true }));
		});
	});

	it("동기화가 되찾은 그림과 잃은 그림의 수를 알린다", async () => {
		const transport = createMockTransport();
		const { commands } = transport;
		await commands.syncConfigureV1({ targetKind: "folder", folderPath: "D:/Sync", passphrase: "pass" });
		const snapshot = commands.taskSnapshotV1;
		vi.spyOn(commands, "taskSnapshotV1").mockImplementation(async () => {
			const now = await snapshot();
			return { ...now, tasks: [{ ...now.tasks[0], id: "sync-1", createdAtMs: String(Date.now()), taskType: "sync_run_v1", status: "completed", resultText: JSON.stringify({ blobsRestored: 2, blobsLost: 1 }) }, ...now.tasks] } as never;
		});
		history.replaceState(null, "", "#/settings/sync");
		render(App, { transport });
		expect(await screen.findByText("없어졌던 그림 2장을 되찾았습니다.")).toBeInTheDocument();
		expect(screen.getByRole("alert")).toHaveTextContent(/^그림 1장은/);
	});

	describe("라이브러리", () => {
		async function open(hash: string) {
			history.replaceState(null, "", hash);
			const transport = createMockTransport();
			render(App, { transport });
			await nav();
			const main = within(hash.startsWith("#/settings") ? await screen.findByRole("dialog", { name: "설정" }) : screen.getByRole("main"));
			const press = async (name: string | RegExp) => fireEvent.click(await main.findByRole("button", { name }));
			const add = async () => {
				await press("항목 추가");
				await fireEvent.click(await main.findByRole("menuitem", { name: "새로 만들기" }));
			};
			const items = (kind: "status_panel" | "story_card" | "lorebook" | "preset") => transport.commands.libraryListV1(kind, false);
			return { transport, main, press, add, items };
		}

		it("상태창을 만들고 변수를 정하면 저절로 저장된다. 잘못된 이름은 저장하지 않는다", async () => {
			const { main, press, add, items } = await open("#/settings/status");
			await add();
			await main.findByRole("heading", { level: 2, name: "새 상태창" });
			await press("변수 추가");
			await fireEvent.input(main.getByRole("textbox", { name: "이름" }), { target: { value: "호감::도" } });
			expect(await main.findByRole("alert")).toHaveTextContent("이름을 입력해 주세요");
			await fireEvent.input(main.getByRole("textbox", { name: "이름" }), { target: { value: "호감도" } });
			await waitFor(async () => expect(JSON.parse((await items("status_panel"))[0].dataJson).variables[0]).toMatchObject({ key: "호감도", kind: "text", aiWrite: true }), { timeout: 2000 });
		});

		it("정규식은 저장하기 전에 글을 넣어 시험해 본다", async () => {
			const { main, press } = await open("#/settings/regex");
			await press("Strip OOC Notes");
			await press("새 정규식");
			const ask = within(await asked());
			const type = (name: string, value: string) => fireEvent.input(ask.getByRole("textbox", { name }), { target: { value } });
			await type("찾을 패턴", "/비+/g");
			await type("바꿀 내용", "눈");
			await type("시험해 보기", "비비가 온다");
			await waitFor(() => expect(ask.getByRole("status", { name: "결과" })).toHaveTextContent("눈가 온다"));
			await type("찾을 패턴", "/(/g");
			await waitFor(() => expect(ask.getByRole("status", { name: "결과" })).toHaveTextContent("정규식이 올바르지 않습니다."));
			expect(main).toBeDefined();
		});

		it("프리셋을 복제하고, 이름을 바꾸고, 지운다", async () => {
			const { main, press, add, items } = await open("#/settings/presets");
			await add();
			await main.findByRole("heading", { level: 2, name: "새 프리셋" });
			await press("새 프리셋 메뉴");
			await fireEvent.click(await main.findByRole("menuitem", { name: "복제" }));
			await waitFor(async () => expect((await items("preset")).map(i => i.name)).toContain("새 프리셋 사본"));
			await press("새 프리셋 메뉴");
			await fireEvent.click(await main.findByRole("menuitem", { name: "이름 바꾸기" }));
			const ask = within(await asked());
			await fireEvent.input(ask.getByRole("textbox"), { target: { value: "차분한 문체" } });
			await fireEvent.click(ask.getByRole("button", { name: "저장" }));
			expect(await main.findByRole("heading", { level: 2, name: "차분한 문체" })).toBeInTheDocument();
			await press("차분한 문체 메뉴");
			await fireEvent.click(await main.findByRole("menuitem", { name: "삭제…" }));
			await fireEvent.click(within(await asked()).getByRole("button", { name: "삭제" }));
			await waitFor(async () => expect((await items("preset")).map(i => i.name)).not.toContain("차분한 문체"));
		});

		it("월드인포 화면에서 로어북을 만들어 항목을 쓰고, 뒤로 가면 목록이다", async () => {
			const { main, press, add, items } = await open("#/world");
			await add();
			await press("새 로어북에 항목 추가");
			const ask = within(await main.findByRole("region", { name: "새 로어북" }));
			expect(screen.queryByRole("dialog", { name: "새 항목" })).toBeNull();
			const keys = ask.getByRole("textbox", { name: "키워드" });
			await fireEvent.input(keys, { target: { value: "종, /(/" } });
			expect(ask.getByRole("status")).toHaveTextContent("정규식");
			const pattern = String.raw`/종이\s{1,3}울린다/i`;
			await fireEvent.input(keys, { target: { value: "종, " + pattern } });
			expect(ask.queryByRole("status")).toBeNull();
			await fireEvent.input(ask.getByRole("textbox", { name: "내용" }), { target: { value: "비가 오면 종이 두 번 울린다." } });
			await fireEvent.click(ask.getByRole("button", { name: /^종/ }));
			await waitFor(async () => {
				const book = (await items("lorebook")).find(i => i.dataJson.includes("종이 두 번"));
				expect(JSON.parse(book!.dataJson).entries[0]).toMatchObject({ keys: ["종", pattern], content: "비가 오면 종이 두 번 울린다." });
			});
			const row = await ask.findByRole("button", { name: /^종 /, expanded: false });
			expect(row).toHaveAttribute("aria-expanded", "false");
			await fireEvent.click(row);
			expect(row).toHaveAttribute("aria-expanded", "true");
			expect(ask.getByRole("textbox", { name: "키워드" })).toHaveValue("종, " + pattern);
			expect(ask.getByRole("textbox", { name: "내용" })).toHaveValue("비가 오면 종이 두 번 울린다.");
			await fireEvent.click(row);
			expect(row).toHaveAttribute("aria-expanded", "false");
			location.hash = "#/world";
			expect(await main.findByRole("list", { name: "월드인포" })).toBeInTheDocument();
		});
	});

	describe("캐릭터와 페르소나", () => {
		const card = { spec: "chara_card_v2", data: { name: "하루", description: "등대지기", first_mes: "{{user}}, 왔구나. 나는 {{char}}야.", alternate_greetings: ["비가 오네."], extensions: { kept: 1 } } };
		/** Answers the next file window with these files. */
		function choose(...files: File[]) {
			vi.spyOn(HTMLInputElement.prototype, "click").mockImplementationOnce(function (this: HTMLInputElement) {
				Object.defineProperty(this, "files", { value: files });
				this.dispatchEvent(new Event("change"));
			});
		}
		async function open(hash: string) {
			history.replaceState(null, "", hash);
			const transport = createMockTransport();
			render(App, { transport });
			await nav();
			return { transport, page: within(hash.startsWith("#/settings") ? await screen.findByRole("dialog", { name: "설정" }) : screen.getByRole("main")) };
		}

		async function soloTrashFixture() {
			history.replaceState(null, "", "#/characters");
			const transport = createMockTransport();
			const c = transport.commands;
			const target = await c.storyCreatePersonV1({ kind: "character", name: "Solo target" });
			const make = async (title: string, meta: object = {}) => {
				const story = await c.storyCreateV1({ title, personaId: "person-me", clockDriver: "manual", initialClockAtMs: "0", metaJson: JSON.stringify(meta) });
				await c.storyAddCastMemberV1(story.id, target.id);
				return story;
			};
			const solo = await make("Solo");
			const shared = await make("Shared");
			await c.storyAddCastMemberV1(shared.id, "person-yuna");
			const daily = await make("Daily", { daily: true });
			const phone = await make("From phone", { fromDaily: true });
			const parent = await make("Parent");
			await c.storyAppendEventV1({ storyId: parent.id, channel: "scene", kind: "user", actorId: "person-me", audienceIds: ["person-me", target.id], body: "Branch point" });
			const child = await c.storyForkV1({ parentStoryId: parent.id, title: "Branch", forkSeq: "1" });
			await c.storyAddCastMemberV1(child.id, target.id);
			render(App, { transport });
			await nav();
			const page = within(screen.getByRole("main"));
			async function askDelete() {
				await fireEvent.contextMenu(await page.findByRole("heading", { name: "Solo target", level: 3 }));
				await fireEvent.click(await page.findByRole("menuitem", { name: "삭제…" }));
				return within(await screen.findByRole("dialog", { name: /Solo target.*삭제할까요/ }));
			}
			return { transport, c, target, solo, shared, daily, phone, parent, child, page, askDelete };
		}

		it("단독 대화만 선택적으로 휴지통으로 이동하고 취소 또는 기본 선택은 대화를 보존한다", async () => {
			const f = await soloTrashFixture();
			const mixed = vi.spyOn(f.c, "storyTrashPersonWithSoloV1");
			const ordinary = vi.spyOn(f.c, "storySoftDeleteV1");
			let dialog = await f.askDelete();
			expect(await dialog.findByRole("checkbox", { name: "단독 대화 1개도 휴지통으로 이동" })).not.toBeChecked();
			await fireEvent.click(dialog.getByRole("button", { name: "취소" }));
			expect(mixed).not.toHaveBeenCalled();
			expect(ordinary).not.toHaveBeenCalled();
			dialog = await f.askDelete();
			expect(await dialog.findByRole("checkbox", { name: "단독 대화 1개도 휴지통으로 이동" })).not.toBeChecked();
			await fireEvent.click(dialog.getByRole("button", { name: "삭제" }));
			await waitFor(() => expect(ordinary).toHaveBeenCalledTimes(1));
			expect(mixed).not.toHaveBeenCalled();
			expect((await f.c.storyListV1(false)).some(s => s.id === f.solo.id)).toBe(true);
		});

		it("단독 대화 삭제에 동의하면 확인한 ID만 보내며 공유·폰·분기 이야기는 보존한다", async () => {
			const f = await soloTrashFixture();
			const mixed = vi.spyOn(f.c, "storyTrashPersonWithSoloV1");
			const dialog = await f.askDelete();
			await fireEvent.click(await dialog.findByRole("checkbox", { name: "단독 대화 1개도 휴지통으로 이동" }));
			await fireEvent.click(dialog.getByRole("button", { name: "삭제" }));
			await waitFor(() => expect(mixed).toHaveBeenCalledTimes(1));
			expect(mixed.mock.calls[0][0]).toBe(f.target.id);
			expect(mixed.mock.calls[0][1].storyIds).toEqual([f.solo.id]);
			await waitFor(async () => expect((await f.c.storyListPeopleV1(false)).some(p => p.id === f.target.id)).toBe(false));
			const ids = (await f.c.storyListV1(false)).map(s => s.id);
			expect(ids).not.toContain(f.solo.id);
			expect(ids).toEqual(expect.arrayContaining([f.shared.id, f.daily.id, f.phone.id, f.parent.id, f.child.id]));
		});

		it("확인 이후 다른 인물이 참여하면 단독 대화와 캐릭터 모두 삭제하지 않는다", async () => {
			const f = await soloTrashFixture();
			const mixed = vi.spyOn(f.c, "storyTrashPersonWithSoloV1");
			const ordinary = vi.spyOn(f.c, "storySoftDeleteV1");
			const dialog = await f.askDelete();
			await fireEvent.click(await dialog.findByRole("checkbox", { name: "단독 대화 1개도 휴지통으로 이동" }));
			await f.c.storyAddCastMemberV1(f.solo.id, "person-yuna");
			await fireEvent.click(dialog.getByRole("button", { name: "삭제" }));
			await waitFor(() => expect(mixed).toHaveBeenCalledTimes(1));
			await waitFor(() => expect(toasts.some(toast => toast.text === "삭제하지 못했습니다")).toBe(true));
			expect(ordinary).not.toHaveBeenCalled();
			expect((await f.c.storyListPeopleV1(false)).some(p => p.id === f.target.id)).toBe(true);
			expect((await f.c.storyListV1(false)).some(s => s.id === f.solo.id)).toBe(true);
		});

		it("휴지통으로 이동하는 인물을 즉시 숨기고 실패하면 복구한다", async () => {
			const { transport, page } = await open("#/characters");
			let reject!: (error: unknown) => void;
			const deleted = vi.spyOn(transport.commands, "storySoftDeleteV1").mockImplementationOnce(() => new Promise((_, fail) => (reject = fail)));
			await fireEvent.contextMenu(await page.findByRole("heading", { name: "Yuna", level: 3 }));
			await fireEvent.click(await page.findByRole("menuitem", { name: "삭제…" }));
			await fireEvent.click(within(await screen.findByRole("dialog", { name: /Yuna.*삭제할까요/ })).getByRole("button", { name: "취소" }));
			expect(deleted).not.toHaveBeenCalled();
			expect(await page.findByRole("link", { name: "Yuna" })).toBeInTheDocument();
			await fireEvent.contextMenu(await page.findByRole("heading", { name: "Yuna", level: 3 }));
			await fireEvent.click(await page.findByRole("menuitem", { name: "삭제…" }));
			await fireEvent.click(within(await screen.findByRole("dialog", { name: /Yuna.*삭제할까요/ })).getByRole("button", { name: "삭제" }));
			await waitFor(() => expect(deleted).toHaveBeenCalledTimes(1));
			expect(page.queryByRole("link", { name: "Yuna" })).toBeNull();
			expect(await page.findByText("1개 휴지통으로 이동 중…")).toBeInTheDocument();
			expect((await transport.commands.storyListPeopleV1(false)).some(p => p.id === "person-yuna")).toBe(true);
			reject({ code: "INVALID", message: "INVALID", retryable: false });
			expect(await page.findByRole("link", { name: "Yuna" })).toBeInTheDocument();
			expect(page.queryByText("1개 휴지통으로 이동 중…")).toBeNull();
			expect(toasts.some(toast => toast.text === "삭제하지 못했습니다")).toBe(true);
		});

		it("여러 인물의 휴지통 이동은 확인 전에는 진행 상태일 뿐이며 성공하면 실제 목록에 반영한다", async () => {
			const { transport, page } = await open("#/characters");
			let release!: () => void;
			const commit = transport.commands.storySoftDeleteV1;
			const deleted = vi.spyOn(transport.commands, "storySoftDeleteV1").mockImplementationOnce(async (...args) => {
				await new Promise<void>(done => (release = done));
				return commit(...args);
			});
			await fireEvent.click(await page.findByRole("button", { name: "여러 개 선택" }));
			await fireEvent.click(await page.findByRole("button", { name: "Yuna" }));
			await fireEvent.click(await page.findByRole("button", { name: "Minji" }));
			await fireEvent.click(page.getByRole("button", { name: "삭제" }));
			await fireEvent.click(within(await screen.findByRole("dialog", { name: "2개를 삭제할까요?" })).getByRole("button", { name: "삭제" }));
			await waitFor(() => expect(deleted).toHaveBeenCalledTimes(1));
			expect(await page.findByText("2개 휴지통으로 이동 중…")).toBeInTheDocument();
			expect(page.queryByRole("link", { name: "Yuna" })).toBeNull();
			expect(page.queryByRole("link", { name: "Minji" })).toBeNull();
			expect((await transport.commands.storyListPeopleV1(false)).filter(p => ["person-yuna", "person-minji"].includes(p.id))).toHaveLength(2);
			release();
			await waitFor(() => expect(page.queryByText("2개 휴지통으로 이동 중…")).toBeNull());
			expect(page.queryByRole("link", { name: "Yuna" })).toBeNull();
			expect(page.queryByRole("link", { name: "Minji" })).toBeNull();
			expect((await transport.commands.storyListPeopleV1(false)).filter(p => ["person-yuna", "person-minji"].includes(p.id))).toHaveLength(0);
		});

		it("영구 삭제에서는 응답 전에 인물을 숨기지 않는다", async () => {
			history.replaceState(null, "", "#/characters");
			const transport = createMockTransport();
			await transport.commands.appSettingsSetV1({ deletePermanently: true });
			let reject!: (error: unknown) => void;
			const preview = vi.spyOn(transport.commands, "storyPreviewSoloTrashV1");
			const deleted = vi.spyOn(transport.commands, "storySoftDeleteV1").mockImplementationOnce(() => new Promise((_, fail) => (reject = fail)));
			render(App, { transport });
			await nav();
			const page = within(screen.getByRole("main"));
			await fireEvent.contextMenu(await page.findByRole("heading", { name: "Yuna", level: 3 }));
			await fireEvent.click(await page.findByRole("menuitem", { name: "삭제…" }));
			const dialog = within(await screen.findByRole("dialog", { name: /Yuna.*삭제할까요/ }));
			expect(dialog.getByText("영구 삭제합니다. 되돌릴 수 없습니다.")).toBeInTheDocument();
			expect(dialog.getByText(/단독 대화는 영구 삭제하지 않습니다/)).toBeInTheDocument();
			expect(dialog.queryByRole("checkbox")).toBeNull();
			expect(preview).not.toHaveBeenCalled();
			await fireEvent.click(dialog.getByRole("button", { name: "삭제" }));
			await waitFor(() => expect(deleted).toHaveBeenCalledTimes(1));
			expect(await page.findByRole("link", { name: "Yuna" })).toBeInTheDocument();
			expect(page.queryByText("1개 휴지통으로 이동 중…")).toBeNull();
			reject({ code: "INVALID", message: "INVALID", retryable: false });
			await waitFor(() => expect(toasts.some(toast => toast.text === "삭제하지 못했습니다")).toBe(true));
		});

		it("휴지통 이동 실패가 다른 인물 페이지로 이동한 뒤 상태를 되돌리지 않는다", async () => {
			const { transport, page } = await open("#/characters");
			let reject!: (error: unknown) => void;
			const deleted = vi.spyOn(transport.commands, "storySoftDeleteV1").mockImplementationOnce(() => new Promise((_, fail) => (reject = fail)));
			await fireEvent.click(await page.findByRole("button", { name: "여러 개 선택" }));
			await fireEvent.click(await page.findByRole("button", { name: "Yuna" }));
			await fireEvent.click(page.getByRole("button", { name: "삭제" }));
			await fireEvent.click(within(await screen.findByRole("dialog", { name: "1개를 삭제할까요?" })).getByRole("button", { name: "삭제" }));
			await waitFor(() => expect(deleted).toHaveBeenCalledTimes(1));
			expect(await page.findByText("1개 휴지통으로 이동 중…")).toBeInTheDocument();
			location.hash = "#/personas";
			await screen.findByRole("heading", { name: "페르소나", level: 1 });
			expect(screen.queryByText("1개 휴지통으로 이동 중…")).toBeNull();
			reject({ code: "INVALID", message: "INVALID", retryable: false });
			await waitFor(() => expect(toasts.some(toast => toast.text === "삭제하지 못했습니다")).toBe(true));
			expect(location.hash).toBe("#/personas");
			expect(screen.queryByRole("link", { name: "Yuna" })).toBeNull();
			location.hash = "#/characters";
			expect(await screen.findByRole("link", { name: "Yuna" })).toBeInTheDocument();
		});

		it("상세 페이지에서 확인한 삭제도 정확한 인물로 전달되고 성공한 뒤 목록으로 이동한다", async () => {
			const { transport, page } = await open("#/characters/person-yuna");
			const deleted = vi.spyOn(transport.commands, "storySoftDeleteV1");
			await fireEvent.click(await page.findByRole("button", { name: "Yuna 메뉴" }));
			await fireEvent.click(await page.findByRole("menuitem", { name: "삭제…" }));
			await fireEvent.click(within(await screen.findByRole("dialog", { name: /Yuna.*삭제할까요/ })).getByRole("button", { name: "삭제" }));
			await waitFor(() => expect(deleted).toHaveBeenCalledTimes(1));
			expect(deleted.mock.calls[0].slice(0, 2)).toEqual(["person", ["person-yuna"]]);
			await waitFor(() => expect(location.hash).toBe("#/characters"));
			expect(page.queryByRole("link", { name: "Yuna" })).toBeNull();
		});

		it("인물 목록에서 여러 캐릭터를 확인 후 함께 삭제한다", async () => {
			const { transport, page } = await open("#/characters");
			const deleted = vi.spyOn(transport.commands, "storySoftDeleteV1");
			await fireEvent.click(await page.findByRole("button", { name: "여러 개 선택" }));
			const cards = await page.findAllByRole("button", { pressed: false });
			const yuna = cards.find(card => card.textContent?.trim() === "Yuna")!;
			const minji = cards.find(card => card.textContent?.trim() === "Minji")!;
			await fireEvent.click(yuna);
			await fireEvent.click(minji);
			expect(await page.findByText("2개 선택")).toBeInTheDocument();
			expect(location.hash).toBe("#/characters");
			await fireEvent.click(page.getByRole("button", { name: "삭제" }));
			const dialog = within(await screen.findByRole("dialog", { name: "2개를 삭제할까요?" }));
			await fireEvent.click(dialog.getByRole("button", { name: "취소" }));
			expect(deleted).not.toHaveBeenCalled();
			await fireEvent.click(page.getByRole("button", { name: "삭제" }));
			await fireEvent.click(within(await screen.findByRole("dialog", { name: "2개를 삭제할까요?" })).getByRole("button", { name: "삭제" }));
			await waitFor(() => expect(deleted).toHaveBeenCalledTimes(1));
			expect(deleted.mock.calls[0].slice(0, 2)).toEqual(["person", ["person-yuna", "person-minji"]]);
			await waitFor(() => expect(page.queryByRole("link", { name: "Yuna" })).toBeNull());
			expect(await transport.commands.storyListV1(false)).not.toHaveLength(0);
		});

		it("검색 변경으로 숨겨진 캐릭터는 선택 및 삭제 대상에서 제외한다", async () => {
			const { transport, page } = await open("#/characters");
			const deleted = vi.spyOn(transport.commands, "storySoftDeleteV1");
			await fireEvent.click(await page.findByRole("button", { name: "이름이나 태그로 검색" }));
			await fireEvent.input(page.getByRole("searchbox"), { target: { value: "Yuna" } });
			await fireEvent.click(page.getByRole("button", { name: "여러 개 선택" }));
			await fireEvent.click(await page.findByRole("button", { name: "Yuna" }));
			expect(await page.findByText("1개 선택")).toBeInTheDocument();
			await fireEvent.input(page.getByRole("searchbox"), { target: { value: "Minji" } });
			expect(await page.findByText("0개 선택")).toBeInTheDocument();
			expect(page.getByRole("button", { name: "삭제" })).toBeDisabled();
			await fireEvent.click(await page.findByRole("button", { name: "모두 선택" }));
			expect(await page.findByRole("button", { name: "Minji", pressed: true })).toBeInTheDocument();
			await fireEvent.click(page.getByRole("button", { name: "삭제" }));
			await fireEvent.click(within(await screen.findByRole("dialog", { name: "1개를 삭제할까요?" })).getByRole("button", { name: "삭제" }));
			await waitFor(() => expect(deleted).toHaveBeenCalledTimes(1));
			expect(deleted.mock.calls[0].slice(0, 2)).toEqual(["person", ["person-minji"]]);
			expect((await transport.commands.storyListPeopleV1(false)).some(p => p.id === "person-yuna")).toBe(true);
		});

		it("페르소나도 목록에서 선택해 삭제하고 남은 이야기는 유지한다", async () => {
			history.replaceState(null, "", "#/personas");
			const transport = createMockTransport();
			const extra = await transport.commands.storyCreatePersonV1({ kind: "persona", name: "Test persona" });
			const before = (await transport.commands.storyListV1(false)).map(story => story.id);
			const deleted = vi.spyOn(transport.commands, "storySoftDeleteV1");
			render(App, { transport });
			await nav();
			const page = within(screen.getByRole("main"));
			await fireEvent.click(await page.findByRole("button", { name: "여러 개 선택" }));
			await fireEvent.click(await page.findByRole("button", { name: "Test persona" }));
			await fireEvent.click(page.getByRole("button", { name: "삭제" }));
			await fireEvent.click(within(await screen.findByRole("dialog", { name: "1개를 삭제할까요?" })).getByRole("button", { name: "삭제" }));
			await waitFor(() => expect(deleted).toHaveBeenCalledTimes(1));
			expect(deleted.mock.calls[0].slice(0, 2)).toEqual(["person", [extra.id]]);
			await waitFor(async () => expect((await transport.commands.storyListPeopleV1(false)).some(p => p.id === extra.id)).toBe(false));
			expect((await transport.commands.storyListV1(false)).map(story => story.id)).toEqual(before);
		});

		it("페르소나 별명을 정규화해 저장하고 목록에서 검색한다", async () => {
			history.replaceState(null, "", "#/personas/person-me");
			const transport = createMockTransport();
			await transport.commands.storyUpdatePersonV1({ id: "person-me", metaJson: JSON.stringify({ favorite: true, existing: "keep" }) });
			const before = (await transport.commands.storyListPeopleV1(false)).find(p => p.id === "person-me")!;
			const rendered = render(App, { transport });
			await nav();
			const page = within(screen.getByRole("main"));
			const aliases = await page.findByRole("textbox", { name: "별명 (쉼표로 구분)" });
			expect(aliases).toHaveValue("");
			await fireEvent.input(aliases, { target: { value: " 달빛, , Moon, moon, 달빛 " } });
			await fireEvent.change(aliases);
			await waitFor(async () => {
				const saved = (await transport.commands.storyListPeopleV1(false)).find(p => p.id === before.id)!;
				expect(JSON.parse(saved.metaJson)).toMatchObject({ aliases: ["달빛", "Moon"], favorite: true, existing: "keep" });
				expect(saved.name).toBe(before.name);
				expect(saved.cardJson).toBe(before.cardJson);
			});
			rendered.unmount();
			render(App, { transport });
			expect(await screen.findByRole("textbox", { name: "별명 (쉼표로 구분)" })).toHaveValue("달빛, Moon");
			location.hash = "#/personas";
			const list = within(await screen.findByRole("main"));
			await fireEvent.click(await list.findByRole("button", { name: "이름이나 별명, 태그로 검색" }));
			await fireEvent.input(list.getByRole("searchbox"), { target: { value: "moon" } });
			await fireEvent.click(await list.findByRole("link", { name: before.name }));
			const again = await screen.findByRole("textbox", { name: "별명 (쉼표로 구분)" });
			await fireEvent.input(again, { target: { value: "" } });
			await fireEvent.change(again);
			await waitFor(async () => expect(JSON.parse((await transport.commands.storyListPeopleV1(false)).find(p => p.id === before.id)!.metaJson)).toMatchObject({ aliases: [], existing: "keep" }));
		});

		const bring = async (page: ReturnType<typeof within>) => {
			await fireEvent.click(await page.findByRole("button", { name: "캐릭터 추가" }));
			await fireEvent.click(page.getByRole("menuitem", { name: "카드 가져오기" }));
		};

		it("카드를 가져와 첫 인사로 이야기를 시작한다", async () => {
			const { transport, page } = await open("#/characters");
			const start = vi.spyOn(transport.commands, "storyStartV1");
			choose(new File([JSON.stringify(card)], "haru.json", { type: "application/json" }));
			await bring(page);
			expect(await page.findByRole("heading", { level: 2, name: "하루" })).toBeInTheDocument();
			await fireEvent.click(page.getByRole("tab", { name: "첫 인사" }));
			await fireEvent.click(page.getByRole("button", { name: "다음 인사" }));
			expect(page.getByText("비가 오네.")).toBeInTheDocument();
			await fireEvent.click(page.getByRole("button", { name: "이야기 시작" }));
			expect(await screen.findByRole("heading", { level: 1, name: "하루" })).toBeInTheDocument();
			const sent = start.mock.calls[0][0];
			expect(sent.openings).toEqual(["Me, 왔구나. 나는 하루야.", "비가 오네."]);
			expect(sent.from).toEqual({ kind: "people", ids: [sent.openerId] });
		});

		it("설정에서 폴더 ZIP과 대화 로그를 한 번에 불러오고, 대화는 누구의 것인지 묻고, 무엇이 들어왔는지 알려 준다", async () => {
			const { transport, page } = await open("#/settings/data");
			vi.spyOn(transport.commands, "tavernImportArchiveCheckedV1").mockResolvedValue({ kind: "user_folder", createdPersonIds: ["person-yuna", "person-minji"], createdRegexItemIds: [], createdStoryIds: ["story-root"], counts: { characters: 2, personas: 1, images: 0, chats: 1, lorebooks: 3, presets: 0, regexSets: 0, quickReplies: 0, warnings: ["themes/dark.json"] } });
			const log = vi.spyOn(transport.commands, "tavernImportChatJsonlV1");
			choose(new File(["PK"], "default-user.zip"), new File([`${JSON.stringify({ user_name: "Me", character_name: "Yuna" })}\n{}`], "비 오는 날.jsonl"));
			const row = (await page.findByText("SillyTavern에서 불러오기")).closest<HTMLElement>(".row")!;
			await fireEvent.click(within(row).getByRole("button", { name: "파일 선택" }));
			const ask = within(await screen.findByRole("dialog", { name: "누구의 대화인가요?" }));
			expect(await ask.findByRole("button", { name: "캐릭터: Yuna" })).toBeInTheDocument();
			await fireEvent.click(ask.getByRole("button", { name: "불러오기" }));
			const done = within(await screen.findByRole("dialog", { name: "불러왔습니다" }));
			expect([...done.getAllByRole("term")].map(x => `${x.textContent}${x.nextElementSibling!.textContent}`)).toEqual(["캐릭터2", "페르소나1", "대화2", "월드인포3"]);
			expect(done.getByText("빠진 항목 1개")).toBeInTheDocument();
			expect(log.mock.calls[0][0]).toMatchObject({ title: "비 오는 날", characterId: "person-yuna" });
			await fireEvent.click(done.getByRole("button", { name: "캐릭터 보기" }));
			await waitFor(() => expect(location.hash).toBe("#/characters"));
			expect(screen.queryByRole("dialog", { name: "불러왔습니다" })).toBeNull();
		});

		it("캐릭터를 V2 카드, CHARX, 묶음으로도 내보낸다", async () => {
			const { transport, page } = await open("#/characters");
			const link = vi.spyOn(HTMLAnchorElement.prototype, "click").mockImplementation(() => {});
			URL.createObjectURL ??= () => "blob:file";
			const [card, whole, bundle] = [vi.spyOn(transport.commands, "tavernExportCharacterV1"), vi.spyOn(transport.commands, "tavernExportArchiveV1"), vi.spyOn(transport.commands, "tavernExportBundleV1")];
			for (const [i, name] of ["JSON 카드 (V2)", "CHARX (표정 포함)", "카드·월드인포·정규식 묶음"].entries()) {
				await fireEvent.contextMenu(await page.findByRole("heading", { level: 3, name: "Yuna" }));
				await fireEvent.click(await page.findByRole("menuitem", { name: "내보내기…" }));
				await fireEvent.click(await page.findByRole("menuitem", { name }));
				await waitFor(() => expect(link).toHaveBeenCalledTimes(i + 1));
			}
			expect(card.mock.calls[0][0]).toMatchObject({ personId: "person-yuna", format: "json_v2" });
			expect(whole.mock.calls[0][0]).toMatchObject({ personId: "person-yuna" });
			expect(bundle.mock.calls[0][0]).toMatchObject({ personId: "person-yuna", includePng: true });
			link.mockRestore();
		});

		it("목록에서 즐겨찾고, 메뉴로 바로 시작한다", async () => {
			const { transport, page } = await open("#/characters");
			await fireEvent.click(await page.findByRole("button", { name: "Yuna 즐겨찾기" }));
			expect(await page.findByRole("button", { name: "Yuna 즐겨찾기 해제" })).toHaveAttribute("aria-pressed", "true");
			await fireEvent.contextMenu(page.getByRole("heading", { level: 3, name: "Yuna" }));
			expect(page.getAllByRole("menuitem").map(i => i.textContent)).toEqual(["이야기 시작", "편집", "즐겨찾기 해제", "내보내기…", "삭제…"]);
			await fireEvent.click(page.getByRole("menuitem", { name: "이야기 시작" }));
			expect(await screen.findByRole("heading", { level: 1, name: "Yuna" })).toBeInTheDocument();
			expect(screen.queryByRole("dialog")).toBeNull();
			const made = (await transport.commands.storyListV1(false)).find(s => s.title === "Yuna")!;
			expect((await transport.commands.storyListCastV1(made.id)).map(c => c.personId)).toContain("person-yuna");
		});

		it("인물을 넣은 카드로 시작하면 모두 들어오고, 나중에 넣은 인물도 그 이야기에 들어온다", async () => {
			const { transport, page } = await open("#/characters");
			const { commands } = transport;
			choose(new File([JSON.stringify(card)], "haru.json"));
			await bring(page);
			await fireEvent.click(await page.findByRole("button", { name: "편집" }));
			const add = async (name: string) => {
				await fireEvent.click(await page.findByRole("button", { name: "인물 추가" }));
				const ask = within(await screen.findByRole("dialog"));
				await fireEvent.input(ask.getByRole("textbox"), { target: { value: name } });
				await fireEvent.click(ask.getByRole("button", { name: "저장" }));
				await within(await page.findByRole("list", { name: "이 카드의 인물" })).findByText(name);
			};
			await add("하나");
			await add("두리");
			const host = (await commands.storyListPeopleV1(false)).find(p => p.name === "하루")!;
			await fireEvent.click(await page.findByRole("button", { name: t("people.editDone") }));
			await fireEvent.click(await page.findByRole("button", { name: "이야기 시작" }));
			expect(await screen.findByRole("heading", { level: 1, name: "하루" })).toBeInTheDocument();
			const story = (await commands.storyListV1(false)).find(s => s.title === "하루")!;
			const names = async () => (await commands.storyListCastV1(story.id)).filter(c => c.kind !== "persona").length;
			expect(await names()).toBe(2);
			location.hash = `#/characters/${host.id}/edit`;
			await add("세나");
			expect(await names()).toBe(3);

			location.hash = `#/story/${story.id}`;
			await screen.findByRole("heading", { level: 1, name: "하루" });
			await aboutStory("같은 설정으로 새로 시작");
			await waitFor(async () => expect((await commands.storyListV1(false)).filter(s => s.title === "하루")).toHaveLength(2));
			const again = (await commands.storyListV1(false)).find(s => s.title === "하루" && s.id !== story.id)!;
			expect(JSON.parse(again.metaJson).hostId).toBe(host.id);
			expect((await commands.storyListCastV1(again.id)).filter(c => c.kind !== "persona")).toHaveLength(3);
		});

		it("읽지 못하는 파일은 이름과 함께 알린다", async () => {
			const { page } = await open("#/characters");
			choose(new File(["not a card"], "memo.json"));
			await bring(page);
			expect(await screen.findByRole("alert")).toHaveTextContent("memo.json");
		});

		it("캐릭터는 대화 버튼 위에 설명이 있고, 아래 탭은 소개글부터 대화, 갤러리를 오간다", async () => {
			const { page } = await open("#/characters/person-yuna");
			expect((await page.findAllByRole("tab")).map(tab => tab.textContent)).toEqual(["소개글", "대화", "갤러리"]);
			expect(page.getByRole("tab", { name: "소개글" })).toHaveAttribute("aria-selected", "true");
			const [about, start] = [page.getByText("아직 설명이 없습니다."), page.getByRole("button", { name: "이야기 시작" })];
			expect(about.compareDocumentPosition(start) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy();
			expect(page.getByRole("tabpanel", { name: "소개글" })).toHaveTextContent("아직 소개글이 없습니다.");
			expect(page.queryByRole("navigation", { name: "목차" })).toBeNull();
			await fireEvent.click(page.getByRole("button", { name: "편집" }));
			expect(location.hash).toBe("#/characters/person-yuna/edit");
			expect(await page.findByRole("region", { name: t("card.basics") })).toBeInTheDocument();
			expect(page.queryByRole("tab", { name: t("people.introText") })).toBeNull();
			expect(page.getByRole("button", { name: "이미지 변경" })).toBeInTheDocument();
			await fireEvent.click(page.getByRole("button", { name: t("people.editDone") }));
			await waitFor(() => expect(location.hash).toBe("#/characters/person-yuna"));
			await fireEvent.click(await page.findByRole("tab", { name: "대화" }));
			await waitFor(() => expect(location.hash).toBe("#/characters/person-yuna"));
			expect(await page.findByRole("tabpanel", { name: "대화" })).toHaveTextContent("아직 함께한 대화가 없습니다.");
			await fireEvent.click(page.getByRole("tab", { name: "갤러리" }));
			expect(page.getByRole("tabpanel", { name: "갤러리" })).toBeInTheDocument();
			// The tabs leave no steps behind them.
			await fireEvent.click(page.getByRole("button", { name: "뒤로" }));
			await waitFor(() => expect(location.hash).toBe("#/characters"));
		});

		it.each([false, true])("소개글 저장·취소와 빈 소개글 (좁은 화면=%s)", async narrow => {
			setNarrow(narrow);
			const transport = createMockTransport();
			const original = (await transport.commands.storyListPeopleV1(false)).find(p => p.id === "person-yuna")!;
			const text = "  **원본**\n{{char}}  ";
			await transport.commands.storyUpdatePersonV1({ id: original.id, metaJson: JSON.stringify({ ...JSON.parse(original.metaJson), creator_notes: text }) });
			history.replaceState(null, "", "#/characters/person-yuna");
			render(App, { transport });
			const tab = await screen.findByRole("tab", { name: "소개글" }, { timeout: 15000 });
			const page = within(screen.getByRole("main"));
			const stored = async () => JSON.parse((await transport.commands.storyListPeopleV1(false)).find(p => p.id === original.id)!.metaJson).creator_notes;
			const pencil = page.getByRole("button", { name: "소개글 편집" });
			expect(pencil.closest("[role=tabpanel]")).toBe(page.getByRole("tabpanel", { name: t("people.introText") }));
			expect(tab.nextElementSibling).not.toBe(pencil);
			await fireEvent.keyDown(tab, { key: "ArrowRight" });
			expect(page.getByRole("tab", { name: "대화" })).toHaveAttribute("aria-selected", "true");
			const edit = page.getByRole("button", { name: "편집" });
			expect(edit.previousElementSibling).toContainElement(page.getByRole("button", { name: "이야기 시작" }));
			await fireEvent.click(page.getByRole("tab", { name: t("people.introText") }));
			await fireEvent.click(await page.findByRole("button", { name: t("people.editIntro") }));
			const field = await page.findByRole("textbox", { name: "소개글" });
			expect(field).toHaveValue(text);
			await fireEvent.input(field, { target: { value: "버릴 글" } });
			await fireEvent.click(page.getByRole("button", { name: "취소" }));
			expect(await stored()).toBe(text);
			await fireEvent.click(page.getByRole("tab", { name: t("people.introText") }));
			await fireEvent.click(await page.findByRole("button", { name: t("people.editIntro") }));
			await fireEvent.input(await page.findByRole("textbox", { name: "소개글" }), { target: { value: "" } });
			await fireEvent.click(page.getByRole("button", { name: "저장" }));
			await waitFor(async () => expect(await stored()).toBe(""));
			expect(await page.findByText("아직 소개글이 없습니다.")).toBeInTheDocument();
			await fireEvent.click(edit);
			expect(await page.findByRole("textbox", { name: "설명" })).toBeInTheDocument();
			expect(page.queryByRole("textbox", { name: "소개글" })).toBeNull();
		});

		it("소개글은 HTML로 꾸미고, 스크립트는 켠 뒤에만 따로 된 칸에서 돈다", async () => {
			const { transport, page } = await open("#/characters/person-yuna");
			const seen = vi.spyOn(transport.commands, "htmlScriptViewV1").mockResolvedValue("http://htmlview.localhost/1");
			const meta = async () => JSON.parse((await transport.commands.storyListPeopleV1(false)).find(p => p.id === "person-yuna")!.metaJson);
			const write = async (text: string) => {
				await fireEvent.click(await page.findByRole("button", { name: "소개글 편집" }));
				const field = await page.findByRole("textbox", { name: "소개글" });
				await fireEvent.input(field, { target: { value: text } });
				await fireEvent.click(page.getByRole("button", { name: "저장" }));
				await waitFor(async () => expect((await meta()).creator_notes).toBe(text));
				await fireEvent.click(page.getByRole("tab", { name: "소개글" }));
			};
			await write("**등대**에 삽니다");
			expect((await within(await page.findByRole("tabpanel", { name: "소개글" })).findByText("등대")).tagName).toBe("STRONG");
			// It does not take the place of the description.
			expect(page.getByText("아직 설명이 없습니다.")).toBeInTheDocument();
			await write("<style>b{color:red}</style><b>{{char}}</b>");
			const still = await page.findByTitle("Yuna 소개글");
			expect(still).toHaveAttribute("sandbox", "allow-same-origin");
			expect(still.getAttribute("srcdoc")).toContain("<b>Yuna</b>");
			expect(page.queryByRole("note")).toBeNull();
			await write("<b>{{user}}</b><script>document.title</script>");
			expect((await page.findByTitle("Yuna 소개글")).getAttribute("srcdoc")).not.toContain("document.title");
			expect(seen).not.toHaveBeenCalled();
			await fireEvent.click(within(page.getByRole("note")).getByRole("button", { name: "스크립트 켜기" }));
			await waitFor(() => expect(page.getByTitle("Yuna 소개글")).toHaveAttribute("src", "http://htmlview.localhost/1"));
			expect(page.getByTitle("Yuna 소개글")).toHaveAttribute("sandbox", "allow-scripts");
			// It stays where it is, or its scripts would begin anew again and again.
			await new Promise(done => setTimeout(done, 700));
			expect(seen).toHaveBeenCalledTimes(1);
			// The isolated frame receives a generic reader name and can display external media.
			expect(seen).toHaveBeenCalledWith(expect.stringContaining("<b>User</b>"), true);
			expect((await meta()).introScripts).toBe(true);
			// Where they cannot run, the words still show.
			seen.mockRejectedValue({ code: "VALIDATION" });
			await write("<b>글</b><script>1</script>");
			expect(await page.findByText(/스크립트를 실행할 수 없어/)).toBeInTheDocument();
			expect(page.getByTitle("Yuna 소개글").getAttribute("srcdoc")).toContain("<b>글</b>");
		});

		it("카드를 고쳐도 화면에 없는 내용은 남는다", async () => {
			const { transport, page } = await open("#/characters");
			choose(new File([JSON.stringify(card)], "haru.json"));
			await bring(page);
			await fireEvent.click(await page.findByRole("button", { name: "편집" }));
			expect(location.hash).toMatch(/\/edit$/);
			const field = await page.findByRole("textbox", { name: "설명" });
			const person = (await transport.commands.storyListPeopleV1(false)).find(p => p.name === "하루")!;
			await fireEvent.input(field, { target: { value: "바다를 떠난 등대지기" } });
			await fireEvent.change(field);
			await waitFor(async () => {
				const saved = (await transport.commands.storyListPeopleV1(false)).find(p => p.id === person.id)!;
				expect(saved.cardJson).toBe(person.cardJson.replace("등대지기", "바다를 떠난 등대지기"));
			});
		});

		it("저장이 오가는 동안 이어서 친 글은 옛 글로 돌아가지 않는다", async () => {
			const { transport, page } = await open("#/characters");
			choose(new File([JSON.stringify(card)], "haru.json"));
			await bring(page);
			await fireEvent.click(await page.findByRole("button", { name: "편집" }));
			const [about, nature] = [await page.findByRole("textbox", { name: "설명" }), page.getByRole("textbox", { name: "성격" })];
			const real = transport.commands.storyUpdatePersonV1;
			let first = true;
			vi.spyOn(transport.commands, "storyUpdatePersonV1").mockImplementation(async input => {
				const slow = first;
				first = false;
				await new Promise(done => setTimeout(done, slow ? 300 : 0));
				return real(input);
			});
			const write = async (field: HTMLElement, value: string) => {
				await fireEvent.input(field, { target: { value } });
				await fireEvent.change(field);
			};
			await write(about, "바다를 떠난");
			await write(nature, "조용하다");
			await fireEvent.input(about, { target: { value: "바다를 떠난 등대지깄" } });
			await new Promise(done => setTimeout(done, 400));
			expect(about).toHaveValue("바다를 떠난 등대지깄");
			await fireEvent.input(about, { target: { value: "바다를 떠난 등대지기" } });
			await waitFor(
				async () => {
					const saved = JSON.parse((await transport.commands.storyListPeopleV1(false)).find(p => p.name === "하루")!.cardJson);
					expect(saved.data ?? saved).toMatchObject({ description: "바다를 떠난 등대지기", personality: "조용하다" });
				},
				{ timeout: 2500 },
			);
			expect(about).toHaveValue("바다를 떠난 등대지기");
		});

		it("새 페르소나를 기본으로 정하면 목록에 표시된다", async () => {
			const { page } = await open("#/personas");
			await fireEvent.click(await page.findByRole("button", { name: "새 페르소나" }));
			const name = await page.findByRole("textbox", { name: "이름" });
			await fireEvent.input(name, { target: { value: "여행자" } });
			await fireEvent.change(name);
			await fireEvent.click(page.getByRole("button", { name: "기본으로 설정" }));
			await fireEvent.click(within(await nav()).getByRole("link", { name: "페르소나" }));
			expect((await page.findByRole("link", { name: "여행자" })).closest("li")).toHaveTextContent("기본");
		});
	});

	it("이야기 메뉴에서 이름을 바꾸고, 지울 때는 한 번 묻는다", async () => {
		const transport = createMockTransport();
		const remove = vi.spyOn(transport.commands, "storySoftDeleteV1");
		render(App, { transport });
		await story();
		await fireEvent.click(screen.getByRole("button", { name: "Bookstore Saturday 메뉴" }));
		await fireEvent.click(screen.getByRole("menuitem", { name: "이름 바꾸기" }));
		const field = screen.getByRole("textbox", { name: "제목" });
		await fireEvent.input(field, { target: { value: "토요일 서점" } });
		await fireEvent.submit(field.closest("form")!);
		await screen.findAllByRole("link", { name: "토요일 서점" });

		await fireEvent.click(screen.getByRole("button", { name: "토요일 서점 메뉴" }));
		await fireEvent.click(screen.getByRole("menuitem", { name: "삭제…" }));
		expect(remove).not.toHaveBeenCalled();
		await fireEvent.click(screen.getByRole("button", { name: "삭제" }));
		await waitFor(() => expect(screen.queryByRole("link", { name: "토요일 서점" })).toBeNull());
		expect(remove).toHaveBeenCalledOnce();
	});

	it("시작하지 못하면 이유를 보여 주고, 일부만 되면 띠로 알린다", async () => {
		const failed = render(App, { transport: createMockTransport({ health: fixtures.healthStates.initializationFailed }) });
		expect(await screen.findByRole("heading", { name: "앱을 시작하지 못했습니다" })).toBeInTheDocument();
		expect(screen.getByText(/DB_OPEN_FAILED/)).toBeInTheDocument();
		failed.unmount();
		render(App, { transport: createMockTransport({ health: fixtures.healthStates.degraded }) });
		expect(await screen.findByText(/일부 기능이 작동하지 않습니다/)).toBeInTheDocument();
	});
});
