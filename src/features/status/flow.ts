// 변수 흐름 통계 (M58): 메시지마다 AI가 바꾼 변수(meta.varChanges)를 이야기 순서대로 모아
// 변수마다 값이 어떻게 흘렀는지(시작 값 → 바뀐 값들), 몇 번 바뀌었는지, 숫자면 최소·최대를 낸다.
// 사용자가 손으로 바꾼 값은 기록이 없어 흐름에 들어가지 않는다 (history.ts와 같음).

type Change = { key: string; from: string | null; to: string };
type Msg = { id?: string; meta?: unknown };

export interface FlowPoint {
	/** 메시지 번호 (1부터) */
	no: number;
	messageId?: string;
	from: string | null;
	to: string;
	/** 숫자로 읽히면 그 값 */
	num: number | null;
}

export interface VarFlow {
	key: string;
	points: FlowPoint[];
	/** 첫 바뀜 전의 값 (없으면 null) */
	start: string | null;
	/** 마지막 값 */
	last: string;
	/** 모든 값(시작 포함)이 숫자인가 */
	numeric: boolean;
	min: number | null;
	max: number | null;
	/** 숫자면 처음 → 끝 변화량 */
	delta: number | null;
}

const toNum = (v: string | null | undefined): number | null => {
	if (v === null || v === undefined) return null;
	const t = String(v).trim();
	if (!t || !/^[-+]?(\d+\.?\d*|\.\d+)(e[-+]?\d+)?$/i.test(t)) return null;
	const n = Number(t);
	return Number.isFinite(n) ? n : null;
};

function changesOf(m: Msg): Change[] {
	const c = (m.meta as { varChanges?: unknown } | null | undefined)?.varChanges;
	return Array.isArray(c) ? (c.filter((x) => x && typeof (x as Change).key === "string") as Change[]) : [];
}

/** 메시지 목록 → 변수별 흐름 (많이 바뀐 것부터, 같으면 이름 순) */
export function varFlows(messages: readonly Msg[]): VarFlow[] {
	const byKey = new Map<string, FlowPoint[]>();
	messages.forEach((m, i) => {
		for (const c of changesOf(m)) {
			const to = String(c.to ?? "");
			const list = byKey.get(c.key) ?? [];
			list.push({ no: i + 1, messageId: m.id, from: c.from ?? null, to, num: toNum(to) });
			byKey.set(c.key, list);
		}
	});
	const out: VarFlow[] = [];
	for (const [key, points] of byKey) {
		const start = points[0].from;
		const startNum = toNum(start);
		const numeric = points.every((p) => p.num !== null) && (start === null || startNum !== null);
		const nums = numeric ? [...(startNum !== null ? [startNum] : []), ...points.map((p) => p.num as number)] : [];
		out.push({
			key,
			points,
			start,
			last: points[points.length - 1].to,
			numeric,
			min: nums.length ? Math.min(...nums) : null,
			max: nums.length ? Math.max(...nums) : null,
			delta: numeric && nums.length ? (points[points.length - 1].num as number) - nums[0] : null,
		});
	}
	return out.sort((a, b) => b.points.length - a.points.length || a.key.localeCompare(b.key));
}

/** 메시지마다 바뀐 변수 수 (이야기 중 변수가 많이 움직인 곳) */
export function changeActivity(messages: readonly Msg[]): number[] {
	return messages.map((m) => changesOf(m).length);
}
