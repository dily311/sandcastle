export const SWIPE_MIN_X = 60;
export const SWIPE_MAX_Y = 40;
export const EDGE = 24;

export type Swipe = "left" | "right" | null;

export function swipeOf(from: { x: number; y: number }, to: { x: number; y: number }): Swipe {
	const dx = to.x - from.x;
	const dy = Math.abs(to.y - from.y);
	if (dy > SWIPE_MAX_Y || Math.abs(dx) < SWIPE_MIN_X) return null;
	return dx > 0 ? "right" : "left";
}

export function edgeOf(x: number, width: number): "left" | "right" | null {
	if (x < EDGE) return "left";
	if (x > width - EDGE) return "right";
	return null;
}
