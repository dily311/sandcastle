// 스케줄을 사람이 읽는 글로 (5-A-3·4). 계산(어느 칸·색)은 백엔드 schedule.rs가 하고, 여기는 보이는 글과 색 묶음만.
import type { Band, ScheduleSlot } from "$ipc/bindings";

/** 바쁨 숫자 → 색 묶음 (백엔드 schedule::band와 같은 규칙) */
export function bandOf(busy: number, sleep: boolean): Band {
	if (sleep || busy <= 0) return "sleep";
	if (busy >= 80) return "busy";
	if (busy >= 50) return "medium";
	return "free";
}

/** 요일 목록 → 글. 매일 / 평일 / 주말 / 그 밖은 요일 이름을 이어서 (0 = 일요일) */
export function daysLabel(days: number[], names: { everyday: string; weekdays: string; weekend: string; day: (d: number) => string }): string {
	const set = [...new Set(days.filter((d) => d >= 0 && d <= 6))].sort((a, b) => a - b);
	const key = set.join(",");
	if (key === "0,1,2,3,4,5,6") return names.everyday;
	if (key === "1,2,3,4,5") return names.weekdays;
	if (key === "0,6") return names.weekend;
	// 월요일부터 보이게 (일요일은 끝으로)
	return [...set.filter((d) => d !== 0), ...set.filter((d) => d === 0)].map(names.day).join("·");
}

/** 보기 순서: 시작 시각 → 요일 */
export function sortSlots(slots: ScheduleSlot[]): ScheduleSlot[] {
	return [...slots].sort((a, b) => a.start.localeCompare(b.start) || (a.days[0] ?? 0) - (b.days[0] ?? 0));
}
