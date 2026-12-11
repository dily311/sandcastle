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

/** 항목(위키) 보기의 한 항목: 같은 키워드를 가진 기억 묶음 (M87) */
export type MemoryEntity = { name: string; subject: MemorySubjectType; nodes: MemoryNode[] };

/** 이 수 이상의 기억이 같은 키워드를 가져야 항목으로 본다 */
export const ENTITY_MIN_NODES = 2;

/**
 * 키워드로 기억을 묶어 항목 목록을 만든다 (지운 기억 제외). 키워드는 대소문자·앞뒤 공백을 무시하고 처음 본 표기를 이름으로 쓴다.
 * 항목의 종류는 묶인 기억에서 가장 많은 종류(사건·기타보다 인물·장소 등을 먼저), 순서는 기억 수 → 이름
 */
export function groupByEntity(nodes: readonly MemoryNode[]): MemoryEntity[] {
	const byKey = new Map<string, { name: string; nodes: MemoryNode[] }>();
	for (const n of nodes) {
		if (n.lifecycle === "tombstoned") continue;
		const seen = new Set<string>();
		for (const raw of n.keywords) {
			const name = raw.trim();
			const key = name.toLowerCase();
			if (!name || seen.has(key)) continue;
			seen.add(key);
			const e = byKey.get(key) ?? { name, nodes: [] };
			e.nodes.push(n);
			byKey.set(key, e);
		}
	}
	const weak: MemorySubjectType[] = ["event", "unknown"];
	const out: MemoryEntity[] = [];
	for (const { name, nodes: list } of byKey.values()) {
		if (list.length < ENTITY_MIN_NODES) continue;
		const counts = new Map<MemorySubjectType, number>();
		for (const n of list) counts.set(n.subjectType, (counts.get(n.subjectType) ?? 0) + 1);
		const subject = [...counts.entries()].sort(
			(a, b) => Number(weak.includes(a[0])) - Number(weak.includes(b[0])) || b[1] - a[1] || BOARD_COLUMNS.indexOf(a[0]) - BOARD_COLUMNS.indexOf(b[0]),
		)[0][0];
		list.sort((a, b) => a.createdAt - b.createdAt || a.id.localeCompare(b.id));
		out.push({ name, subject, nodes: list });
	}
	return out.sort((a, b) => b.nodes.length - a.nodes.length || a.name.localeCompare(b.name));
}

/** 로어북 항목으로 옮길 글: 기억마다 한 줄 (생긴 순) */
export function entityLoreContent(e: MemoryEntity): string {
	return e.nodes.map((n) => `- ${n.content.trim()}`).join("\n");
}
