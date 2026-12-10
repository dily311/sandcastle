// 기억 보드 (칸반): 무엇에 대한 기억인지(인물·사건·아이템·장소·단체·개념·기타)별 열과 열 사이 이동
import type { MemoryNode, MemorySubjectType } from "$ipc/bindings";

/** 보드의 열 순서 (왼쪽 → 오른쪽) */
export const BOARD_COLUMNS: readonly MemorySubjectType[] = ["person", "event", "item", "place", "group", "concept", "unknown"];

/** 지운 기억을 빼고 열별로 나눈다. 열 안에서는 고정한 것 먼저, 그다음 최근에 바뀐 것 먼저 */
export function groupBySubject(nodes: readonly MemoryNode[]): Record<MemorySubjectType, MemoryNode[]> {
	const out = Object.fromEntries(BOARD_COLUMNS.map((c) => [c, [] as MemoryNode[]])) as Record<MemorySubjectType, MemoryNode[]>;
	for (const n of nodes) {
		if (n.lifecycle === "tombstoned") continue;
		out[n.subjectType].push(n);
	}
	for (const col of BOARD_COLUMNS) {
		out[col].sort((a, b) => Number(b.pinned) - Number(a.pinned) || b.updatedAt - a.updatedAt || a.id.localeCompare(b.id));
	}
	return out;
}

/** 키보드 ←/→로 옮길 옆 열. 끝이면 null */
export function adjacentColumn(from: MemorySubjectType, dir: -1 | 1): MemorySubjectType | null {
	return BOARD_COLUMNS[BOARD_COLUMNS.indexOf(from) + dir] ?? null;
}
