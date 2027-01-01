import { fireEvent, render, screen } from "@testing-library/svelte";
import { expect, it, vi } from "vitest";
import MusicWidget from "./MusicWidget.svelte";
import { tick } from "svelte";

const { poll, action } = vi.hoisted(() => ({ poll: vi.fn(), action: vi.fn() }));
vi.mock("$/lib/bindings", () => ({ commands: { musicWidgetPollV1: poll, musicWidgetActionV1: action } }));
it("draws only metadata and disables its controls after the main heartbeat stops", async () => {
	vi.useFakeTimers();
	poll.mockResolvedValueOnce({ epoch: "2", title: "Synthetic", artist: "Artist", status: "paused", position: 5, duration: 30, canPlay: true, canPause: false, canSkip: false, canSeek: true }).mockResolvedValue(null);
	action.mockResolvedValue(true);
	const view = render(MusicWidget);
	try {
		await tick();
		await vi.advanceTimersByTimeAsync(0);
		expect(screen.getByText("Synthetic")).toBeVisible();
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
