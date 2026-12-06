// 기억 보드 (칸반): 승격 상태별 열과 열 사이 이동 규칙
import type { MemoryNode, PromotionState } from "$ipc/bindings";

/** 보드의 열 순서 (왼쪽 → 오른쪽) */
export const BOARD_COLUMNS: readonly PromotionState[] = ["shared", "candidate", "local", "demoted"];

/** 백엔드 상태 머신과 같은 승격 전이 허용 여부 (shared/demoted -> candidate 금지) */
export function isPromotionTransitionAllowed(from: PromotionState, to: PromotionState): boolean {
	if (from === to) return true;
	if (to === "candidate") return from === "local";
	return true;
}

/** 지운 기억을 빼고 열별로 나눈다. 열 안에서는 고정한 것 먼저, 그다음 최근에 바뀐 것 먼저 */
export function groupByPromotion(nodes: readonly MemoryNode[]): Record<PromotionState, MemoryNode[]> {
	const out: Record<PromotionState, MemoryNode[]> = { shared: [], candidate: [], local: [], demoted: [] };
	for (const n of nodes) {
		if (n.lifecycle === "tombstoned") continue;
		out[n.promotion].push(n);
	}
	for (const col of BOARD_COLUMNS) {
		out[col].sort((a, b) => Number(b.pinned) - Number(a.pinned) || b.updatedAt - a.updatedAt || a.id.localeCompare(b.id));
	}
	return out;
}

/** 키보드 ←/→로 옮길 옆 열. 막힌 전이는 건너뛰고, 더 없으면 null */
export function adjacentColumn(from: PromotionState, dir: -1 | 1): PromotionState | null {
	let i = BOARD_COLUMNS.indexOf(from) + dir;
	while (i >= 0 && i < BOARD_COLUMNS.length) {
		const to = BOARD_COLUMNS[i];
		if (isPromotionTransitionAllowed(from, to)) return to;
		i += dir;
	}
	return null;
}
