// 관계도 스냅샷 (M60·M93): 요약 조각마다 받은 인물 관계(from → to, 말, 결)를 인물 관계도 보드에 배치.
// 화면 그리기와 떨어진 순수 계산이라 테스트로 확인한다.
import type { Relation } from "$ipc/bindings";

export type Tone = "positive" | "negative" | "neutral" | "mixed";
export interface MapNode {
	name: string;
	x: number;
	y: number;
}
export type EdgeChange = "new" | "changed" | "same";
export interface MapEdge {
	rel: Relation;
	/** 화살표 선 (SVG path) */
	d: string;
	/** 말 붙일 자리 */
	lx: number;
	ly: number;
	change: EdgeChange;
}

/** 인물 순서: 처음 나온 차례 (스냅샷이 바뀌어도 자리가 덜 흔들리게 이전 순서를 먼저) */
export function nodeOrder(rels: readonly Relation[], prevOrder: readonly string[] = []): string[] {
	const seen = new Set<string>();
	for (const r of rels) {
		seen.add(r.from);
		seen.add(r.to);
	}
	const out = prevOrder.filter((n) => seen.has(n));
	for (const r of rels) {
		for (const n of [r.from, r.to]) if (!out.includes(n)) out.push(n);
	}
	return out;
}

const key = (r: Relation) => `${r.from}\u0000${r.to}`;

/** 이전 스냅샷과 비교해 새로 생긴·바뀐 관계 */
export function edgeChange(r: Relation, prev: readonly Relation[] | null): EdgeChange {
	if (!prev) return "same";
	const p = prev.find((x) => key(x) === key(r));
	if (!p) return "new";
	return p.label !== r.label || p.tone !== r.tone ? "changed" : "same";
}

/** 이전에 있다가 사라진 관계 */
export function dropped(rels: readonly Relation[], prev: readonly Relation[] | null): Relation[] {
	if (!prev) return [];
	const now = new Set(rels.map(key));
	return prev.filter((p) => !now.has(key(p)));
}

// ---- 인물 관계도 보드 (M93): 드라마 인물 관계도처럼 가운데 주인공, 둘레에 인물, 방향마다 한 줄 ----

/** 관계가 가장 많은 사람 (같으면 앞 순서) — 보드 가운데에 둔다 */
export function centerName(rels: readonly Relation[], order: readonly string[]): string | null {
	const deg = new Map<string, number>();
	for (const r of rels) {
		deg.set(r.from, (deg.get(r.from) ?? 0) + 1);
		deg.set(r.to, (deg.get(r.to) ?? 0) + 1);
	}
	let best: string | null = null;
	for (const n of order) if ((deg.get(n) ?? 0) > (best ? (deg.get(best) ?? 0) : 0)) best = n;
	return best;
}

export interface BoardEdge extends MapEdge {
	/** 말 칸이 곡선의 어느 쪽에 붙는지 (양방향이면 서로 반대쪽) */
	side: -1 | 0 | 1;
}

/**
 * 보드 배치: 3명 이상이면 `center`를 가운데, 나머지를 둘레에. 양방향 관계는 두 화살표가 서로 반대로 크게 휘어
 * 곡선 꼭대기의 말 칸이 겹치지 않게 한다. `r`는 인물 칸 반지름 — 화살표가 칸 테두리에서 멈추도록.
 */
export function boardLayout(
	rels: readonly Relation[],
	prev: readonly Relation[] | null,
	order: readonly string[],
	size: { w: number; h: number; r: number },
	center: string | null,
): { nodes: MapNode[]; edges: BoardEdge[] } {
	const cx = size.w / 2;
	const cy = size.h / 2;
	const useCenter = !!center && order.length >= 3 && order.includes(center);
	const ring = useCenter ? order.filter((n) => n !== center) : [...order];
	const Rx = size.w / 2 - size.r - 24;
	const Ry = size.h / 2 - size.r - 24;
	const nodes: MapNode[] = [];
	if (useCenter) nodes.push({ name: center!, x: cx, y: cy });
	ring.forEach((name, i) => {
		if (ring.length === 1 && !useCenter) return nodes.push({ name, x: cx, y: cy });
		// 가운데를 둔 둘레 2명은 아래 양쪽으로 (위·아래로 두면 셋이 한 줄에 서서 화살표가 가운데 사람을 지나감)
		const a = useCenter && ring.length === 2 ? (i === 0 ? Math.PI * 0.8 : Math.PI * 0.2) : -Math.PI / 2 + (i / ring.length) * Math.PI * 2;
		nodes.push({ name, x: cx + Rx * Math.cos(a), y: cy + Ry * Math.sin(a) });
	});
	// 무리 전체를 화면 가운데로 (둘레 2명이 아래에만 있으면 위가 비지 않게)
	if (nodes.length) {
		const ys = nodes.map((p) => p.y);
		const shift = cy - (Math.min(...ys) + Math.max(...ys)) / 2;
		for (const p of nodes) p.y += shift;
	}
	const at = new Map(nodes.map((p) => [p.name, p]));
	const keys = new Set(rels.map(key));
	const edges: BoardEdge[] = [];
	for (const rel of rels) {
		const a = at.get(rel.from);
		const b = at.get(rel.to);
		if (!a || !b || a === b) continue;
		const dx = b.x - a.x;
		const dy = b.y - a.y;
		const len = Math.hypot(dx, dy) || 1;
		const ux = dx / len;
		const uy = dy / len;
		const both = keys.has(`${rel.to}\u0000${rel.from}`);
		let nx = uy;
		let ny = -ux;
		// 양방향이면 진행 방향 왼쪽으로 휨 — 반대 방향 화살표는 자연히 반대쪽. 꼭대기 간격 = bend
		let bend = both ? Math.min(90, Math.max(56, len * 0.3)) : 0;
		// 곧은 선이 다른 사람 칸을 지나가면 그 사람 반대쪽으로 휨
		if (!bend) {
			const hit = nodes.find((p) => p !== a && p !== b && segDist(p, a, b) < size.r + 24);
			if (hit) {
				const side = (hit.x - a.x) * nx + (hit.y - a.y) * ny;
				if (side > 0) [nx, ny] = [-nx, -ny];
				bend = (size.r + 24) * 2.2;
			}
		}
		const sx = a.x + ux * size.r + nx * bend * 0.25;
		const sy = a.y + uy * size.r + ny * bend * 0.25;
		const ex = b.x - ux * (size.r + 6) + nx * bend * 0.25;
		const ey = b.y - uy * (size.r + 6) + ny * bend * 0.25;
		const mx = (a.x + b.x) / 2 + nx * bend;
		const my = (a.y + b.y) / 2 + ny * bend;
		const d = bend ? `M${sx},${sy} Q${mx},${my} ${ex},${ey}` : `M${sx},${sy} L${ex},${ey}`;
		const lx = bend ? 0.25 * sx + 0.5 * mx + 0.25 * ex : (sx + ex) / 2;
		const ly = bend ? 0.25 * sy + 0.5 * my + 0.25 * ey : (sy + ey) / 2;
		edges.push({ rel, d, lx, ly, change: edgeChange(rel, prev), side: both ? 1 : 0 });
	}
	return { nodes, edges };
}

/** 점 p와 선분 a–b 사이 거리 */
function segDist(p: MapNode, a: MapNode, b: MapNode): number {
	const dx = b.x - a.x;
	const dy = b.y - a.y;
	const t = Math.max(0, Math.min(1, ((p.x - a.x) * dx + (p.y - a.y) * dy) / (dx * dx + dy * dy || 1)));
	return Math.hypot(p.x - (a.x + t * dx), p.y - (a.y + t * dy));
}

/** 사람마다: 그 사람이 남을 어떻게 보는지, 남이 그 사람을 어떻게 보는지 (보드 옆 목록) */
export function byPerson(rels: readonly Relation[], order: readonly string[]): { name: string; sees: Relation[]; seenBy: Relation[] }[] {
	return order
		.map((name) => ({ name, sees: rels.filter((r) => r.from === name), seenBy: rels.filter((r) => r.to === name) }))
		.filter((p) => p.sees.length || p.seenBy.length);
}
