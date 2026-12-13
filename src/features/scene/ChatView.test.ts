import { fireEvent, render, screen, within } from "@testing-library/svelte";
import { tick } from "svelte";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import ChatView from "./ChatView.svelte";
import { createSceneStore, createStubSceneBackend } from "./sceneStore.svelte";

describe("ChatView (scene screen)", () => {
	beforeEach(() => {
		vi.useFakeTimers();
	});

	afterEach(() => {
		vi.useRealTimers();
	});

	it("renders the story list and active story messages, and switches stories on click", async () => {
		const store = createSceneStore(() => createStubSceneBackend({ thinkMs: 200, chunkMs: 100 }));
		render(ChatView, { props: { store } });

		const storyList = screen.getByRole("complementary", { name: "이야기 목록" });
		const log = screen.getByRole("article");

		expect(within(storyList).getByRole("button", { name: /비 오는 날의 서점/ })).toBeInTheDocument();
		expect(within(storyList).getByRole("button", { name: /옥상 벤치의 오후/ })).toBeInTheDocument();
		expect(within(storyList).getByText(/종이 냄새와 따뜻한 커피 향이 번졌다/)).toBeInTheDocument();

		expect(within(log).getByText(/서점 문 앞 처마 아래서 우산을 접으며 유나가 고개를 돌렸다/)).toBeInTheDocument();
		expect(within(log).getByText(/종이 냄새와 따뜻한 커피 향이 번졌다/)).toBeInTheDocument();

		await fireEvent.click(within(storyList).getByRole("button", { name: /옥상 벤치의 오후/ }));
		expect(within(log).getByText(/민지가 자판기에서 뽑은 따뜻한 캔을 건네며 웃었다/)).toBeInTheDocument();
	});

	it("sends on Enter, keeps newline on Shift+Enter, and ignores Enter during IME composition", async () => {
		const store = createSceneStore(() => createStubSceneBackend({ thinkMs: 200, chunkMs: 100 }));
		render(ChatView, { props: { store } });

		const log = screen.getByRole("article");
		const input = screen.getByLabelText("메시지 입력");
		const initialCount = store.events.length;

		await fireEvent.input(input, { target: { value: "첫 줄" } });
		await fireEvent.keyDown(input, { key: "Enter", shiftKey: true });
		expect(store.events.length).toBe(initialCount);
		expect(store.streaming).toBe(false);

		await fireEvent.keyDown(input, { key: "Enter", isComposing: true });
		expect(store.events.length).toBe(initialCount);
		expect(store.streaming).toBe(false);

		await fireEvent.input(input, { target: { value: "창가 자리에 앉자." } });
		await fireEvent.keyDown(input, { key: "Enter" });

		expect(store.events.length).toBe(initialCount + 1);
		expect(within(log).getByText("창가 자리에 앉자.")).toBeInTheDocument();
		expect(input).toHaveValue("");
		expect(store.streaming).toBe(true);
	});

	it("shows the typing indicator while waiting and then streams and commits the reply", async () => {
		const store = createSceneStore(() => createStubSceneBackend({ thinkMs: 300, chunkMs: 150 }));
		render(ChatView, { props: { store } });

		const log = screen.getByRole("article");
		const input = screen.getByLabelText("메시지 입력");
		await fireEvent.input(input, { target: { value: "책 한 권 골라 줄래?" } });
		await fireEvent.keyDown(input, { key: "Enter" });

		expect(screen.getByRole("status", { name: "응답 입력 중" })).toBeInTheDocument();

		await vi.advanceTimersByTimeAsync(300);
		await tick();
		expect(screen.queryByRole("status", { name: "응답 입력 중" })).not.toBeInTheDocument();
		expect(within(log).getByText(/잠깐만, 그 얘기 좀 더 들려줘/)).toBeInTheDocument();
		expect(store.streaming).toBe(true);

		await vi.advanceTimersByTimeAsync(300);
		await tick();
		expect(store.streaming).toBe(false);
		expect(within(log).getByText(/유나가 시선을 맞추며 천천히 고개를 끄덕였다/)).toBeInTheDocument();
		expect(within(log).getByText("책 한 권 골라 줄래?")).toBeInTheDocument();
	});

	it("stops auto-scrolling when the user scrolls up and resumes when back near the bottom", async () => {
		const store = createSceneStore(() => createStubSceneBackend({ thinkMs: 200, chunkMs: 100 }));
		const { container } = render(ChatView, { props: { store } });

		const scroller = container.querySelector<HTMLDivElement>(".sc-chat-scroll");
		expect(scroller).not.toBeNull();

		let currentScrollHeight = 1000;
		Object.defineProperty(scroller!, "scrollHeight", {
			configurable: true,
			get: () => currentScrollHeight,
		});
		Object.defineProperty(scroller!, "clientHeight", {
			configurable: true,
			get: () => 400,
		});

		const input = screen.getByLabelText("메시지 입력");
		await fireEvent.input(input, { target: { value: "비가 그쳤나 봐." } });
		await fireEvent.keyDown(input, { key: "Enter" });
		await tick();
		expect(scroller!.scrollTop).toBe(1000);

		scroller!.scrollTop = 120;
		await fireEvent.scroll(scroller!);

		currentScrollHeight = 1200;
		await vi.advanceTimersByTimeAsync(200);
		await tick();
		expect(scroller!.scrollTop).toBe(120);

		scroller!.scrollTop = 760;
		await fireEvent.scroll(scroller!);

		currentScrollHeight = 1400;
		await vi.advanceTimersByTimeAsync(200);
		await tick();
		expect(scroller!.scrollTop).toBe(1400);
	});
});
