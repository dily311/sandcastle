import { describe, expect, it } from "vitest";
import { advance, choose, durationFor, frameAt } from "./shimejiMachine";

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
	it("freezes on the first sitting frame or still, and never selects missing data", () => {
		const asset = (sha256: string) => ({ source: "blobRef" as const, sha256 });
		const slot = (id: string) => ({ frames: [{ asset: asset(id), durationMs: null }], fps: 12, loopMode: true, footAnchorX: 0.5, footAnchorY: 1 });
		const sprites = { still: asset("still"), walk: slot("bad"), sit: slot("sit"), sleep: slot("sleep") };
		expect(choose(sprites, "walk", false, a => a.sha256 !== "bad")?.frames[0].asset.sha256).toBe("sit");
		expect(choose(sprites, "sleep", true, () => true)?.frames[0].asset.sha256).toBe("still");
		expect(choose(sprites, "walk", false, a => a.sha256 === "still")?.frames[0].asset.sha256).toBe("still");
		expect(choose(sprites, "sleep", false, () => false)).toBeNull();
	});
});
