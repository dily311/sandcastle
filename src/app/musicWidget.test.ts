import { describe, expect, it, vi } from "vitest";
import { snapshotOf, handleWidgetAction } from "./musicWidget";
const fake = () => ({
	origin: "manual", current: { title: "Quiet", artist: "Synthetic", source: { kind: "local" } },
	queue: [{ source: { kind: "local" } }, { source: { kind: "local" } }],
	statusKind: "paused", playing: false, buffering: false, currentTime: 11, duration: 45, switchGen: 99,
	pause: vi.fn(), resume: vi.fn(), next: vi.fn(), previous: vi.fn(), seek: vi.fn(),
});
describe("external player bridge", () => {
	it("publishes only bounded metadata, and rejects stale actions", () => {
		const player = fake();
		const view = snapshotOf(player);
		expect(view).toEqual({ epoch: "99", title: "Quiet", artist: "Synthetic", status: "paused", position: 11, duration: 45, canPlay: true, canPause: false, canSkip: true, canSeek: true });
		expect(handleWidgetAction(player, { epoch: "98", action: { kind: "play" } })).toBe(false);
		expect(player.resume).not.toHaveBeenCalled();
		expect(handleWidgetAction(player, { epoch: "99", action: { kind: "play" } })).toBe(true);
		expect(player.resume).toHaveBeenCalledOnce();
		expect(handleWidgetAction(player, { epoch: "99", action: { kind: "seek", seconds: 100 } })).toBe(false);
		expect(handleWidgetAction(player, { epoch: "99", action: { kind: "seek", seconds: null } })).toBe(false);
		expect(player.seek).not.toHaveBeenCalled();
	});
	it("cannot expose story playback or use widget controls to open YouTube", () => {
		const player = fake();
		player.origin = "story";
		expect(snapshotOf(player).title).toBe("");
		expect(handleWidgetAction(player, { epoch: "99", action: { kind: "play" } })).toBe(false);
		player.origin = "manual";
		player.queue[1].source.kind = "youtube";
		expect(snapshotOf(player).canSkip).toBe(false);
		expect(handleWidgetAction(player, { epoch: "99", action: { kind: "next" } })).toBe(false);
		player.current.source.kind = "youtube";
		expect(snapshotOf(player).canPlay).toBe(false);
	});
});
