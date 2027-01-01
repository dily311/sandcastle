import type { ShimejiSpritesV1_Serialize as Sprites, ShimejiAssetRefV1 as Asset } from "$/lib/bindings";

export type Pose = "walk" | "sit" | "sleep";
export const poses: Pose[] = ["walk", "sit", "sleep"];
export const scales = [0.75, 1, 1.25, 1.5];
export const keyOf = (asset: Asset) => asset.source + ":" + asset.sha256;

/** Long walking intervals, short rests, and finite naps; all sampled once on entry. */
export function durationFor(pose: Pose, random = Math.random): number {
	const [min, range] = pose === "walk" ? [6000, 8000] : pose === "sit" ? [1500, 3500] : [4000, 6000];
	return min + Math.round(range * Math.max(0, Math.min(1, random())));
}

export function advance(pose: Pose, elapsed: number, duration: number, random = Math.random): Pose {
	if (elapsed < duration) return pose;
	if (pose === "walk") return "sit";
	if (pose === "sit") return random() < 0.35 ? "sleep" : "walk";
	return "walk";
}

export function choose(s: Sprites, pose: Pose, reduced: boolean, available: (asset: Asset) => boolean) {
	const slot = s[pose];
	if (!reduced && slot.frames.length && slot.frames.every(f => available(f.asset))) return slot;
	const still = s.still && available(s.still) ? s.still : null;
	const sitting = s.sit.frames[0]?.asset;
	const seated = sitting && available(sitting) ? sitting : null;
	const asset = (reduced ? still ?? seated : seated ?? still)
		?? poses.flatMap(p => s[p].frames).find(f => available(f.asset))?.asset;
	if (!asset) return null;
	return {
		...(asset === seated ? s.sit : slot), frames: [{ asset, durationMs: null }],
		...(asset === still ? { footAnchorX: 0.5, footAnchorY: 1 } : {}),
		loopMode: false, frozen: true,
	};
}

export function frameAt(elapsed: number, durations: number[], loop: boolean) {
	const total = durations.reduce((a, b) => a + b, 0);
	let time = loop ? elapsed % total : elapsed;
	for (let i = 0; i < durations.length; i++) {
		time -= durations[i];
		if (time < 0) return i;
	}
	return durations.length - 1;
}
