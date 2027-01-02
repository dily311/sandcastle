import { fireEvent, render, screen } from "@testing-library/svelte";
import { expect, it, vi } from "vitest";
import MusicWidget from "./MusicWidget.svelte";
import { tick } from "svelte";

const { poll, action } = vi.hoisted(() => ({ poll: vi.fn(), action: vi.fn() }));
vi.mock("$/lib/bindings", () => ({ commands: { musicWidgetPollV1: poll, musicWidgetActionV1: action } }));
const panel = { revision: "1", listed: false, shuffle: false, repeat: "off", volume: 70, muted: false, order: "none", manualActive: true, rows: [{ title: "First", credits: "Artist", selected: true, canPlay: true, context: { memberships: [], resetArt: true } }], choices: ["All music"], chosen: 0, playlists: ["Synthetic list"], current: { memberships: [], resetArt: true } };
const snapshot = { epoch: "2", title: "Synthetic", artist: "Artist", status: "paused", position: 5, duration: 30, canPlay: true, canPause: false, canSkip: false, canSeek: true, panel };
it("draws shared album art and metadata and disables its controls after the main heartbeat stops", async () => {
	vi.useFakeTimers();
	poll.mockResolvedValueOnce({ snapshot: snapshot, alwaysOnTop: false }).mockResolvedValue({ snapshot: null, alwaysOnTop: false });
	action.mockResolvedValue(true);
	const view = render(MusicWidget);
	try {
		await tick();
		await vi.advanceTimersByTimeAsync(0);
		expect(screen.getByText("Synthetic")).toBeVisible();
		expect(view.container.querySelector(".cover .art.large")).toBeInTheDocument();
		expect(view.container.querySelector(".times")).toHaveTextContent("0:05");
		const play = screen.getByRole("button", { name: "재생" });
		expect(play).toBeEnabled();
		expect(screen.getByRole("button", { name: "다음 곡" })).toBeDisabled();
		await fireEvent.click(play);
		expect(action).toHaveBeenCalledWith({ epoch: "2", action: { kind: "play" } });
		await vi.advanceTimersByTimeAsync(500);
		await tick();
		expect(screen.queryByText("Synthetic")).toBeNull();
		expect(play).toBeDisabled();
		expect(screen.getByRole("slider", { name: "재생 위치" })).toBeDisabled();
	} finally { view.unmount(); vi.useRealTimers(); }
});

it("widget open, pin and close actions are only available in its context menu and keyboard invocation", async () => {
	vi.useFakeTimers();
	poll.mockReset();
	action.mockReset();
	poll.mockResolvedValue({ snapshot: snapshot, alwaysOnTop: false });
	action.mockResolvedValue(true);
	const rendered = render(MusicWidget);
	try {
		await tick();
		await vi.advanceTimersByTimeAsync(0);
		expect(screen.queryByRole("button", { name: "닫기" })).toBeNull();
		expect(screen.queryByRole("button", { name: "항상 위에 고정" })).toBeNull();
		expect(screen.getAllByRole("button").map(button => button.getAttribute("aria-label"))).toEqual(["재생목록", "무작위 재생", "이전 곡", "재생", "다음 곡", "반복 안 함", "음소거"]);
		await fireEvent.contextMenu(screen.getByText("Synthetic"), { clientX: 30, clientY: 24 });
		const pin = await screen.findByRole("menuitem", { name: "항상 위에 고정" });
		await fireEvent.click(pin);
		expect(action).toHaveBeenCalledWith({ epoch: "", action: { kind: "set_always_on_top", enabled: true } });
		await fireEvent.keyDown(screen.getByRole("button", { name: "재생" }), { key: "F10", shiftKey: true });
		const unpin = await screen.findByRole("menuitem", { name: "항상 위에 고정 해제" });
		await fireEvent.click(unpin);
		expect(action).toHaveBeenCalledWith({ epoch: "", action: { kind: "set_always_on_top", enabled: false } });
		expect(document.activeElement).toBe(screen.getByRole("button", { name: "재생" }));
		await fireEvent.keyDown(screen.getByRole("button", { name: "재생" }), { key: "ContextMenu" });
		await fireEvent.click(await screen.findByRole("menuitem", { name: "음악 위젯 닫기" }));
		expect(action).toHaveBeenLastCalledWith({ epoch: "", action: { kind: "close" } });
		expect(screen.getByRole("slider", { name: "재생 위치" })).toBeInTheDocument();
	} finally { rendered.unmount(); vi.useRealTimers(); }
});

it("reads pinned state from the native window even if the main playback heartbeat is absent", async () => {
		vi.useFakeTimers();
		poll.mockReset();
		action.mockReset();
		poll.mockResolvedValue({ snapshot: null, alwaysOnTop: true });
		action.mockResolvedValue(true);
		const rendered = render(MusicWidget);
		try {
			await tick();
			await vi.advanceTimersByTimeAsync(0);
			expect(screen.getByRole("button", { name: "재생" })).toBeDisabled();
			await fireEvent.contextMenu(screen.getByRole("main"), { clientX: 15, clientY: 20 });
			await fireEvent.click(await screen.findByRole("menuitem", { name: "항상 위에 고정 해제" }));
			expect(action).toHaveBeenCalledWith({ epoch: "", action: { kind: "set_always_on_top", enabled: false } });
		} finally { rendered.unmount(); vi.useRealTimers(); }
	});

it("does not let an older heartbeat undo the acknowledged native pin setting", async () => {
	vi.useFakeTimers();
	poll.mockReset();
	action.mockReset();
	let finishOld: (value: {snapshot: null; alwaysOnTop: boolean}) => void = () => {};
	poll.mockResolvedValueOnce({ snapshot: null, alwaysOnTop: false })
		.mockImplementationOnce(() => new Promise(resolve => (finishOld = resolve)));
	action.mockResolvedValue(true);
	const rendered = render(MusicWidget);
	try {
		await tick();
		await vi.advanceTimersByTimeAsync(0);
		await vi.advanceTimersByTimeAsync(500);
		await fireEvent.contextMenu(screen.getByRole("main"), { clientX: 15, clientY: 20 });
		await fireEvent.click(await screen.findByRole("menuitem", { name: "항상 위에 고정" }));
		finishOld({ snapshot: null, alwaysOnTop: false });
		await vi.advanceTimersByTimeAsync(0);
		await fireEvent.contextMenu(screen.getByRole("main"), { clientX: 15, clientY: 20 });
		expect(screen.getByRole("menuitem", { name: "항상 위에 고정 해제" })).toBeInTheDocument();
	} finally { rendered.unmount(); vi.useRealTimers(); }
});

it("widget has the full shared playback controls, bounded queue selection and context menu", async () => {
	vi.useFakeTimers();
	poll.mockReset(); action.mockReset(); action.mockResolvedValue(true);
	poll.mockResolvedValue({ snapshot: { ...snapshot, panel: { ...panel, listed: true } }, alwaysOnTop: false });
	const rendered = render(MusicWidget);
	try {
		await vi.advanceTimersByTimeAsync(0);
		expect(screen.getByRole("region", { name: "재생목록" })).toBeInTheDocument();
		await fireEvent.click(screen.getByRole("button", { name: "무작위 재생" }));
		expect(action).toHaveBeenLastCalledWith({ epoch: "2", action: { kind: "set_shuffle", enabled: true } });
		await fireEvent.click(screen.getByRole("button", { name: "반복 안 함" }));
		expect(action).toHaveBeenLastCalledWith({ epoch: "2", action: { kind: "set_repeat", repeat: "all" } });
		await fireEvent.change(screen.getByRole("slider", { name: "음량" }), { target: { value: "35" } });
		expect(action).toHaveBeenLastCalledWith({ epoch: "2", action: { kind: "set_volume", volume: 35 } });
		await fireEvent.click(screen.getByRole("button", { name: "음소거" }));
		expect(action).toHaveBeenLastCalledWith({ epoch: "2", action: { kind: "set_muted", muted: true } });
		await fireEvent.click(screen.getByRole("button", { name: /First.*Artist/ }));
		expect(action).toHaveBeenLastCalledWith({ epoch: "2", action: { kind: "play_row", revision: "1", index: 0 } });
		await fireEvent.contextMenu(screen.getByText("First"));
		await fireEvent.click(await screen.findByRole("menuitem", { name: "재생목록에 추가" }));
		await fireEvent.click(await screen.getByRole("menuitemradio", { name: "Synthetic list" }));
		expect(action).toHaveBeenLastCalledWith({ epoch: "2", action: { kind: "add_to_playlist", revision: "1", row: 0, playlist: 0 } });
		await fireEvent.contextMenu(screen.getByText("Synthetic"));
		expect(screen.queryByRole("menuitem", { name: "개인 음악 정지" })).toBeNull();
		expect(screen.getByRole("menuitem", { name: "원래 폴더에서 보기" })).toBeInTheDocument();
		await fireEvent.click(await screen.findByRole("menuitem", { name: "미니 플레이어" }));
		expect(action).toHaveBeenLastCalledWith({ epoch: "", action: { kind: "set_mini", enabled: true } });
		expect(screen.queryByRole("region", { name: "재생목록" })).toBeNull();
		expect(screen.queryByRole("button", { name: "개인 음악 정지" })).toBeNull();
	} finally { rendered.unmount(); vi.useRealTimers(); }
});
it("requests artwork only for visible rows and refreshes the request when the list scrolls", async () => {
	vi.useFakeTimers();
	const rows = ["One", "Two", "Three"].map(title => ({ ...panel.rows[0], title, selected: false }));
	poll.mockReset().mockResolvedValue({ snapshot: { ...snapshot, panel: { ...panel, rows, listed: true } }, alwaysOnTop: false });
	action.mockReset().mockResolvedValue(true);
	const rendered = render(MusicWidget);
	try {
		await vi.advanceTimersByTimeAsync(0);
		await tick();
		const list = rendered.container.querySelector("ol")!;
		let offset = 0;
		list.getBoundingClientRect = () => new DOMRect(0, 0, 100, 50);
		list.querySelectorAll<HTMLElement>("[data-widget-row]").forEach((row, index) => {
			row.getBoundingClientRect = () => new DOMRect(0, index * 50 - offset, 100, 50);
		});
		await vi.advanceTimersByTimeAsync(100);
		expect(action).toHaveBeenLastCalledWith({ epoch: "2", action: { kind: "visible_rows", revision: "1", indices: [0] } });
		offset = 75;
		await fireEvent.scroll(list);
		await vi.advanceTimersByTimeAsync(100);
		expect(action).toHaveBeenLastCalledWith({ epoch: "2", action: { kind: "visible_rows", revision: "1", indices: [1, 2] } });
		await vi.advanceTimersByTimeAsync(600);
		expect(action).toHaveBeenCalledTimes(2);
	} finally { rendered.unmount(); vi.useRealTimers(); }
});
