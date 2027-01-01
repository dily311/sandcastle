import { fireEvent, render, screen } from "@testing-library/svelte";
import { expect, it, vi } from "vitest";
import MusicWidget from "./MusicWidget.svelte";
import { tick } from "svelte";

const { poll, action } = vi.hoisted(() => ({ poll: vi.fn(), action: vi.fn() }));
vi.mock("$/lib/bindings", () => ({ commands: { musicWidgetPollV1: poll, musicWidgetActionV1: action } }));
it("draws shared album art and metadata and disables its controls after the main heartbeat stops", async () => {
	vi.useFakeTimers();
	poll.mockResolvedValueOnce({ snapshot: { epoch: "2", title: "Synthetic", artist: "Artist", status: "paused", position: 5, duration: 30, canPlay: true, canPause: false, canSkip: false, canSeek: true }, alwaysOnTop: false }).mockResolvedValue({ snapshot: null, alwaysOnTop: false });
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
	poll.mockResolvedValue({ snapshot: { epoch: "2", title: "Synthetic", artist: "Artist", status: "paused", position: 5, duration: 30, canPlay: true, canPause: false, canSkip: false, canSeek: true }, alwaysOnTop: false });
	action.mockResolvedValue(true);
	const rendered = render(MusicWidget);
	try {
		await tick();
		await vi.advanceTimersByTimeAsync(0);
		expect(screen.queryByRole("button", { name: "닫기" })).toBeNull();
		expect(screen.queryByRole("button", { name: "항상 위에 고정" })).toBeNull();
		expect(screen.getAllByRole("button").map(button => button.getAttribute("aria-label"))).toEqual(["이전 곡", "재생", "다음 곡"]);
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
