// 폰 캐릭터의 지금 스케줄 상태 (5-A-3, ADR-036). 백엔드가 폰 시계로 계산한 것을 받아 둔다.
// 폰 화면이 열려 있고 "스케줄·선톡" 기능이 켜져 있을 때만 1분마다 다시 받는다 (꺼져 있으면 타이머 없음).
import type { ScheduleStatus } from "$ipc/bindings";
import { call, commands } from "$shared/ipc/client";

const REFRESH_MS = 60_000;

/** 캐릭터 또는 다인봇 출연진의 스케줄 키 (`character` → id, `cast` → `cast:<id>`) */
export function scheduleKey(kind: "character" | "cast" | "persona", id: string): string | null {
	if (kind === "character") return id;
	if (kind === "cast") return `cast:${id}`;
	return null;
}

class PhoneSchedule {
	/** 캐릭터 id → 지금 상태 (스케줄이 없으면 null, 아직 모르면 없음) */
	statuses = $state<Record<string, ScheduleStatus | null>>({});

	async refresh(ids: string[]) {
		if (!ids.length) return;
		const rows = await call(commands.phoneScheduleStatuses(ids), { source: "phone", silent: true }).catch(() => []);
		const next = { ...this.statuses };
		for (const r of rows) next[r.characterId] = r.status ?? null;
		this.statuses = next;
	}

	/** 이 캐릭터들을 지켜본다 (바로 한 번 받고 1분마다). 돌려준 함수로 멈춘다 */
	track(ids: string[]): () => void {
		void this.refresh(ids);
		const timer = setInterval(() => void this.refresh(ids), REFRESH_MS);
		return () => clearInterval(timer);
	}
}

export const phoneSchedule = new PhoneSchedule();
