import { describe, expect, it } from "vitest";
import { advance, choose, frameAt } from "./shimejiMachine";

describe("offline companion", () => {
	it("walks, rests, then sleeps until an explicit wake", () => {
		expect(advance("walk", 11999)).toBe("walk");
		expect(advance("walk", 12000)).toBe("sit");
		expect(advance("sit", 30000)).toBe("sleep");
		expect(advance("sleep", 1e6)).toBe("sleep");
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
