import { describe, expect, it, vi } from "vitest";
import { snapshotOf, handleWidgetAction } from "./musicWidget";
const fake = () => ({
	manualCurrent: { title: "Quiet", artist: "Synthetic", source: { kind: "local" } },
	manualQueue: [{ source: { kind: "local" } }, { source: { kind: "local" } }],
	manualStatusKind: "paused", manualPlaying: false, currentTime: 11, duration: 45, switchGen: 99,
	toggleManual: vi.fn(), nextManual: vi.fn(), previousManual: vi.fn(), seek: vi.fn(),
});
describe("external player bridge", () => {
	it("publishes only bounded metadata, and rejects stale actions", () => {
		const player = fake();
		const view = snapshotOf(player);
		expect(view).toMatchObject({ epoch: "99", title: "Quiet", artist: "Synthetic", status: "paused", position: 11, duration: 45, canPlay: true, canPause: false, canSkip: true, canSeek: true });
		expect(handleWidgetAction(player, { epoch: "98", action: { kind: "play" } })).toBe(false);
		expect(player.toggleManual).not.toHaveBeenCalled();
		expect(handleWidgetAction(player, { epoch: "99", action: { kind: "play" } })).toBe(true);
		expect(player.toggleManual).toHaveBeenCalledOnce();
		expect(handleWidgetAction(player, { epoch: "99", action: { kind: "seek", seconds: 100 } })).toBe(false);
		expect(handleWidgetAction(player, { epoch: "99", action: { kind: "seek", seconds: null } })).toBe(false);
		expect(player.seek).not.toHaveBeenCalled();
	});
	it("cannot expose story playback or use widget controls to open YouTube", () => {
		const player = fake();
		const manual = player.manualCurrent;
		player.manualCurrent = null as unknown as typeof manual;
		player.manualQueue.length = 0;
		expect(snapshotOf(player).title).toBe("");
		expect(handleWidgetAction(player, { epoch: "99", action: { kind: "play" } })).toBe(false);
		player.manualCurrent = manual;
		player.manualQueue = [{ source: { kind: "local" } }, { source: { kind: "youtube" } }];
		expect(snapshotOf(player).canSkip).toBe(false);
		expect(handleWidgetAction(player, { epoch: "99", action: { kind: "next" } })).toBe(false);
		player.manualCurrent.source.kind = "youtube";
		expect(snapshotOf(player).canPlay).toBe(false);
	});
	it("restarts only a retained local manual queue and bounds artwork", () => {
		const player = fake();
		player.manualCurrent = null as unknown as typeof player.manualCurrent;
		expect(snapshotOf(player)).toMatchObject({ title: "", art: null, canPlay: true, canPause: false, canSeek: false });
		expect(handleWidgetAction(player, { epoch: "99", action: { kind: "play" } })).toBe(true);
		expect(player.toggleManual).toHaveBeenCalledOnce();
		player.manualCurrent = fake().manualCurrent;
		player.manualPlaying = true;
		expect(snapshotOf(player, "https://private.invalid/art")).toMatchObject({ status: "playing", canPause: true, art: null });
		expect(snapshotOf(player, "data:image/jpeg;base64,AA==").art).toBe("data:image/jpeg;base64,AA==");
	});
});
