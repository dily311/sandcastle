// 2D RPG 화면의 타일 배치 (4-C-2-1). 장소에는 좌표가 없으므로 연결(길)을 따라 자동으로 놓는다:
// 시작 장소에서 너비 우선으로 퍼지며 몇 걸음 떨어졌는지가 열, 같은 걸음 안의 순서가 행.
// 제작자가 장소 설정에 `mapPos: { x, y }`(칸 좌표)를 적으면 그것을 먼저 쓴다.

export interface LayoutLocation {
	id: string;
	settings?: unknown;
}
export interface LayoutConnection {
	fromId: string;
	toId: string;
}
export interface Cell {
	x: number;
	y: number;
}

function authored(loc: LayoutLocation): Cell | null {
	const pos = (loc.settings as { mapPos?: { x?: unknown; y?: unknown } } | null | undefined)?.mapPos;
	return pos && typeof pos.x === "number" && typeof pos.y === "number" ? { x: pos.x, y: pos.y } : null;
}

/** 장소 id → 칸 좌표. start가 있으면 그 장소부터 퍼진다 (없으면 첫 장소) */
export function layoutLocations(locations: LayoutLocation[], connections: LayoutConnection[], start?: string | null): Map<string, Cell> {
	const out = new Map<string, Cell>();
	const ids = new Set(locations.map((l) => l.id));
	const taken = new Set<string>();
	const key = (c: Cell) => `${c.x},${c.y}`;
	for (const l of locations) {
		const a = authored(l);
		if (a) {
			out.set(l.id, a);
			taken.add(key(a));
		}
	}
	// 길은 양쪽으로 본다 (배치만을 위한 것 — 실제로 갈 수 있는지는 엔진이 정한다)
	const next = new Map<string, string[]>();
	for (const c of connections) {
		if (!ids.has(c.fromId) || !ids.has(c.toId)) continue;
		next.set(c.fromId, [...(next.get(c.fromId) ?? []), c.toId]);
		next.set(c.toId, [...(next.get(c.toId) ?? []), c.fromId]);
	}
	const order = [...locations.map((l) => l.id)];
	if (start && ids.has(start)) order.unshift(start);
	const seen = new Set<string>();
	let columnBase = 0;
	for (const root of order) {
		if (seen.has(root)) continue;
		// 연결된 덩어리 하나: 걸음 수별로 모은다
		const depth = new Map<string, number>([[root, 0]]);
		const queue = [root];
		seen.add(root);
		while (queue.length) {
			const id = queue.shift()!;
			for (const n of next.get(id) ?? []) {
				if (seen.has(n)) continue;
				seen.add(n);
				depth.set(n, depth.get(id)! + 1);
				queue.push(n);
			}
		}
		let maxDepth = 0;
		const rowsAt = new Map<number, number>();
		for (const [id, d] of depth) {
			maxDepth = Math.max(maxDepth, d);
			if (out.has(id)) continue;
			let cell = { x: columnBase + d, y: rowsAt.get(d) ?? 0 };
			while (taken.has(key(cell))) cell = { x: cell.x, y: cell.y + 1 };
			rowsAt.set(d, cell.y + 1);
			out.set(id, cell);
			taken.add(key(cell));
		}
		columnBase += maxDepth + 2; // 덩어리 사이 한 칸 띄움
	}
	return out;
}

export type Direction = "up" | "down" | "left" | "right";
const STEP: Record<Direction, Cell> = { up: { x: 0, y: -1 }, down: { x: 0, y: 1 }, left: { x: -1, y: 0 }, right: { x: 1, y: 0 } };

/**
 * 방향키 이동 (4-C-2-3): 지금 칸에서 그 방향에 있는 갈 수 있는 장소 중 가장 가까운 것.
 * 그 방향 쪽(내적 > 0)만 보고, 곧게 놓인 것을 먼저(벗어난 정도를 거리의 두 배로 셈).
 */
export function neighborInDirection(cells: Map<string, Cell>, at: string, reachable: Iterable<string>, dir: Direction): string | null {
	const here = cells.get(at);
	if (!here) return null;
	const d = STEP[dir];
	let best: { id: string; score: number } | null = null;
	for (const id of reachable) {
		const c = cells.get(id);
		if (!c || id === at) continue;
		const dx = c.x - here.x;
		const dy = c.y - here.y;
		const along = dx * d.x + dy * d.y;
		if (along <= 0) continue;
		const off = Math.abs(dx * d.y) + Math.abs(dy * d.x);
		const score = along + off * 2;
		if (!best || score < best.score) best = { id, score };
	}
	return best?.id ?? null;
}
