// 관계도 스냅샷 (M60): 요약 조각마다 받은 인물 관계(from → to, 말, 결)를 원 위의 점과 화살표로 배치.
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

/**
 * 원 위 배치. 양방향 관계는 선이 겹치지 않게 서로 반대쪽으로 휘게 한다.
 * `r`는 점 반지름 — 화살표가 점 테두리에서 멈추도록.
 */
export function layout(
	rels: readonly Relation[],
	prev: readonly Relation[] | null,
	order: readonly string[],
	size: { w: number; h: number; r: number },
): { nodes: MapNode[]; edges: MapEdge[] } {
	const cx = size.w / 2;
	const cy = size.h / 2;
	const R = Math.min(size.w, size.h) / 2 - size.r - 28;
	const n = order.length;
	const nodes: MapNode[] = order.map((name, i) => {
		if (n === 1) return { name, x: cx, y: cy };
		const a = -Math.PI / 2 + (i / n) * Math.PI * 2;
		return { name, x: cx + R * Math.cos(a), y: cy + R * Math.sin(a) };
	});
	const at = new Map(nodes.map((p) => [p.name, p]));
	const keys = new Set(rels.map(key));
	const edges: MapEdge[] = [];
	for (const rel of rels) {
		const a = at.get(rel.from);
		const b = at.get(rel.to);
		if (!a || !b || a === b) continue;
		const dx = b.x - a.x;
		const dy = b.y - a.y;
		const len = Math.hypot(dx, dy) || 1;
		const ux = dx / len;
		const uy = dy / len;
		// 양방향이면 진행 방향 왼쪽으로 휨 (반대 방향 선은 자연히 반대쪽)
		const bend = keys.has(`${rel.to}\u0000${rel.from}`) ? Math.min(36, len * 0.18) : 0;
		const nx = uy;
		const ny = -ux;
		const sx = a.x + ux * size.r + nx * bend * 0.35;
		const sy = a.y + uy * size.r + ny * bend * 0.35;
		const ex = b.x - ux * (size.r + 4) + nx * bend * 0.35;
		const ey = b.y - uy * (size.r + 4) + ny * bend * 0.35;
		const mx = (a.x + b.x) / 2 + nx * bend;
		const my = (a.y + b.y) / 2 + ny * bend;
		const d = bend ? `M${sx},${sy} Q${mx},${my} ${ex},${ey}` : `M${sx},${sy} L${ex},${ey}`;
		// 곡선 꼭대기(t=0.5)에 말
		const lx = bend ? 0.25 * sx + 0.5 * mx + 0.25 * ex : (sx + ex) / 2;
		const ly = bend ? 0.25 * sy + 0.5 * my + 0.25 * ey : (sy + ey) / 2;
		edges.push({ rel, d, lx, ly, change: edgeChange(rel, prev) });
	}
	return { nodes, edges };
}
