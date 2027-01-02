import { describe, expect, it } from "vitest";
import { advance, choose, durationFor, frameAt, randomAction } from "./shimejiMachine";

describe("offline companion", () => {
	it("walks, pauses, sometimes sleeps and wakes to keep moving", () => {
		expect(advance("walk", 5999, 6000, () => 0)).toBe("walk");
		expect(advance("walk", 6000, 6000, () => 0)).toBe("sit");
		expect(advance("sit", 1500, 1500, () => 0)).toBe("sleep");
		expect(advance("sit", 1500, 1500, () => 0.9)).toBe("walk");
		expect(advance("sleep", 3999, 4000, () => 0)).toBe("sleep");
		expect(advance("sleep", 4000, 4000, () => 0)).toBe("walk");
		expect([durationFor("walk", () => 0), durationFor("walk", () => 1)]).toEqual([6000, 14000]);
		expect([durationFor("sleep", () => 0), durationFor("sleep", () => 1)]).toEqual([4000, 10000]);
	});
	it("honors individual durations and a non-repeating last frame", () => {
		expect(frameAt(199, [50, 150], true)).toBe(1);
		expect(frameAt(200, [50, 150], true)).toBe(0);
		expect(frameAt(200, [50, 150], false)).toBe(1);
	});
	it("keeps valid PNG timings and uses the original anchors when falling back", () => {
		const frames = [50, 100, 150].map(durationMs => ({ asset: { source: "blobRef" as const, sha256: String(durationMs) }, durationMs }));
		const empty = { frames: [], fps: 12, loopMode: true, footAnchorX: 0.5, footAnchorY: 1 };
		const sprites = { still: null, fall: empty, walkLeft: empty, customActions: [], walk: { ...empty, frames, footAnchorX: 0.4 }, sit: empty, sleep: empty };
		expect(choose(sprites, "walk", false, a => a.sha256 !== "100")?.frames).toEqual([frames[0], frames[2]]);
		expect(choose(sprites, "fall", false, a => a.sha256 !== "50")).toMatchObject({ frames: [frames[1]], footAnchorX: 0.4 });
	});
	it("prefers sitting for missing poses and still art for falling or reduced motion", () => {
		const asset = (sha256: string) => ({ source: "blobRef" as const, sha256 });
		const slot = (id: string) => ({ frames: [{ asset: asset(id), durationMs: null }], fps: 12, loopMode: true, footAnchorX: 0.5, footAnchorY: 1 });
		const sprites = { fall: { ...slot("fall"), frames: [] }, walkLeft: slot("left"), customActions: [], still: asset("still"), walk: slot("bad"), sit: slot("sit"), sleep: slot("sleep") };
		const custom = [{ name: "wave", durationMs: 500, weight: 0, slot: slot("wave") }, { name: "nod", durationMs: 700, weight: 100, slot: slot("nod") }];
		expect(randomAction(custom, () => 0)).toBe(1);
		expect(randomAction(custom, () => 0.75)).toBe(-1);
		expect(choose({ ...sprites, customActions: custom }, 0, false, () => true)?.frames[0].asset.sha256).toBe("wave");
		expect(choose({ ...sprites, fall: slot("fall") }, "fall", false, () => true)?.frames[0].asset.sha256).toBe("fall");
		expect(choose(sprites, "walk", false, a => a.sha256 !== "bad")?.frames[0].asset.sha256).toBe("sit");
		expect(choose(sprites, "sleep", true, () => true)?.frames[0].asset.sha256).toBe("still");
		expect(choose(sprites, "walk", false, a => a.sha256 === "still")?.frames[0].asset.sha256).toBe("still");
		expect(choose(sprites, "fall", false, () => true)).toMatchObject({ frames: [{ asset: sprites.still }], footAnchorX: 0.5, footAnchorY: 1 });
		expect(choose(sprites, "sit", false, a => a.sha256 === "still")).toMatchObject({ loopMode: true, frozen: false });
		expect(choose(sprites, "walk", true, () => true)?.frozen).toBe(true);
		expect(choose(sprites, "sleep", false, () => false)).toBeNull();
	});
});
