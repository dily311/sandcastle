import type { ShimejiSpritesV1_Serialize as Sprites, ShimejiAssetRefV1 as Asset } from "$/lib/bindings";

export type Pose = "walk" | "sit" | "sleep";
export type VisualPose = Pose | "fall" | "walkLeft" | number;
export function randomAction(actions: Sprites["customActions"], random = Math.random) {
	const weight = (a: Sprites["customActions"][number]) => a.slot.frames.length ? a.weight : 0;
	let point = random() * (100 + actions.reduce((sum, a) => sum + weight(a), 0));
	return actions.findIndex(a => (point -= weight(a)) < 0);
}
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

export function choose(s: Sprites, pose: VisualPose, reduced: boolean, available: (asset: Asset) => boolean) {
	const slot = typeof pose === "number" ? s.customActions[pose]?.slot : s[pose];
	if (!reduced && slot) {
		const frames = slot.frames.filter(f => available(f.asset));
		if (frames.length) return { ...slot, frames, frozen: false };
	}
	const still = s.still && available(s.still) ? s.still : null;
	const seated = s.sit.frames.find(f => available(f.asset));
	if (still && (reduced || pose === "fall" || !seated)) {
		return {
			frames: [{ asset: still, durationMs: null }], fps: 12, loopMode: true,
			footAnchorX: 0.5, footAnchorY: 1, frozen: reduced,
		};
	}
	if (seated) return { ...s.sit, frames: [seated], frozen: reduced };
	for (const slot of [s.walk, s.sleep, s.walkLeft, s.fall, ...s.customActions.map(a => a.slot)]) {
		const frame = slot.frames.find(f => available(f.asset));
		if (frame) return { ...slot, frames: [frame], frozen: reduced };
	}
	return null;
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
