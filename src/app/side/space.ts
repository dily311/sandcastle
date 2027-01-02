/** Places memories in a box by the words they share, and draws the box as seen from an eye. */
export type Point = [x: number, y: number, z: number];
export interface Eye {
	yaw: number;
	pitch: number;
	zoom: number;
	/** What comes to the middle when looked at closely. */
	center: Point;
}

const wordsOf = (text: string) => text.toLowerCase().match(/[\p{L}\p{N}]+/gu) ?? [];
/** Pairs of letters, so that forms of a word are still alike. */
const pieces = (text: string) => wordsOf(text).flatMap(word => (word.length < 3 ? [word] : Array.from({ length: word.length - 1 }, (_, i) => word.slice(i, i + 2))));

function vectors(texts: string[]): Map<string, number>[] {
	const counts = texts.map(text => {
		const count = new Map<string, number>();
		for (const piece of pieces(text)) count.set(piece, (count.get(piece) ?? 0) + 1);
		return count;
	});
	const seen = new Map<string, number>();
	for (const count of counts) for (const piece of count.keys()) seen.set(piece, (seen.get(piece) ?? 0) + 1);
	return counts.map(count => {
		const own = new Map([...count].map(([piece, n]) => [piece, (1 + Math.log(n)) * Math.log(1 + texts.length / seen.get(piece)!)] as const));
		const length = Math.hypot(...own.values()) || 1;
		return new Map([...own].map(([piece, n]) => [piece, n / length] as const));
	});
}
/** The three directions in which the texts differ most. The same texts always come to the same places. */
export function placesOf(texts: string[]): Point[] {
	const n = texts.length;
	if (n < 2) return texts.map(() => [0, 0, 0]);
	const all = vectors(texts);
	const holders = new Map<string, [number, number][]>();
	all.forEach((vector, i) => vector.forEach((weight, piece) => holders.set(piece, [...(holders.get(piece) ?? []), [i, weight]])));
	const alike = Array.from({ length: n }, () => new Float64Array(n));
	for (const held of holders.values()) for (const [i, a] of held) for (const [j, b] of held) alike[i][j] += a * b;
	const means = alike.map(row => row.reduce((sum, x) => sum + x, 0) / n);
	const mean = means.reduce((sum, x) => sum + x, 0) / n;
	alike.forEach((row, i) => row.forEach((x, j) => (row[j] = x - means[i] - means[j] + mean)));
	const axes = [0, 1, 2].map(axis => {
		let now = Array.from({ length: n }, (_, i) => Math.sin((i + 1) * (axis + 1.7)));
		let strength = 0;
		for (let turn = 0; turn < 40; turn++) {
			const next = alike.map(row => row.reduce((sum, x, j) => sum + x * now[j], 0));
			strength = Math.hypot(...next);
			if (strength < 1e-9) return now.map(() => 0);
			now = next.map(x => x / strength);
		}
		alike.forEach((row, i) => row.forEach((x, j) => (row[j] = x - strength * now[i] * now[j])));
		const most = Math.max(...now.map(Math.abs)) || 1;
		return now.map(x => x / most);
	});
	return texts.map((_, i) => [axes[0][i], axes[1][i], axes[2][i]]);
}
export const middleOf = (points: Point[]): Point => {
	const sum = points.reduce<Point>((a, b) => [a[0] + b[0], a[1] + b[1], a[2] + b[2]], [0, 0, 0]);
	return points.length ? [sum[0] / points.length, sum[1] / points.length, sum[2] / points.length] : [0, 0, 0];
};

export const START: Eye = { yaw: 0.5, pitch: 0.35, zoom: 1, center: [0, 0, 0] };
export const ZOOM = { min: 0.7, max: 5, step: 1.4 };
/** Not so far that the box stands on its head. */
const TILT = 1.4;
/** From the eye to the middle, where half the box is 1. */
const AWAY = 4;

/** `near` is 1 in the middle, and more for what is closer. */
export function project(point: Point, { yaw, pitch, zoom, center }: Eye, width: number, height: number) {
	const drawn = Math.max(0, Math.min(1, zoom - 1));
	const [x, y, z] = point.map((value, axis) => value - center[axis] * drawn);
	const side = x * Math.cos(yaw) + z * Math.sin(yaw);
	const front = z * Math.cos(yaw) - x * Math.sin(yaw);
	const up = y * Math.cos(pitch) - front * Math.sin(pitch);
	const deep = front * Math.cos(pitch) + y * Math.sin(pitch);
	const near = AWAY / (AWAY - Math.min(deep, AWAY / 2));
	const unit = (Math.min(width, height) / 3.5) * zoom * near;
	return { x: width / 2 + side * unit, y: height / 2 - up * unit, near };
}
export const limit = (eye: Eye): Eye => ({ ...eye, pitch: Math.max(-TILT, Math.min(TILT, eye.pitch)), zoom: Math.max(ZOOM.min, Math.min(ZOOM.max, eye.zoom)) });
/** Turned the shorter way, until the point is in front. */
export function facing(point: Point, eye: Eye): Eye {
	const [x, y, z] = point;
	const goal = Math.atan2(-x, z);
	const turns = Math.round((eye.yaw - goal) / (2 * Math.PI));
	return limit({ yaw: goal + turns * 2 * Math.PI, pitch: Math.atan2(y, Math.hypot(x, z)) / 2, zoom: eye.zoom, center: point });
}
const corners = [-1, 1].flatMap(x => [-1, 1].flatMap(y => [-1, 1].map((z): Point => [x, y, z])));
export const EDGES = corners.flatMap((from, i) => corners.slice(i + 1).filter(to => from.filter((x, axis) => x !== to[axis]).length === 1).map(to => [from, to] as const));
