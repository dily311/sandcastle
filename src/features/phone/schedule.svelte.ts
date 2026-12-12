// 폰 캐릭터의 지금 스케줄 상태 (5-A-3, ADR-036). 백엔드가 폰 시계로 계산한 것을 받아 둔다.
// 폰 화면이 열려 있고 "스케줄·선톡" 기능이 켜져 있을 때만 1분마다 다시 받는다 (꺼져 있으면 타이머 없음).
import type { ScheduleStatus } from "$ipc/bindings";
import { call, commands } from "$shared/ipc/client";

const REFRESH_MS = 60_000;

/** 캐릭터 또는 다인봇 출연진의 스케줄 키 (`character` → id, `cast` → `cast:<id>`) */
export function scheduleKey(kind: string, id: string): string | null {
	if (kind === "character") return id;
	if (kind === "cast") return `cast:${id}`;
	return null;
}

/** 대화별 일과 열쇠 (M97-12): 캐릭터 출연진의 그 대화방 몫은 `cast:<id>@<대화방 id>` */
export function overrideKey(key: string, host: string): string {
	return `${key}@${host}`;
}

class PhoneSchedule {
	/** 캐릭터 id → 지금 상태 (스케줄이 없으면 null, 아직 모르면 없음) */
	statuses = $state<Record<string, ScheduleStatus | null>>({});
	/** 대화방 id → 그 대화방 몫 일과가 있는 열쇠들 (M97-12) */
	overrides = $state<Record<string, string[]>>({});

	async loadOverrides(host: string) {
		const keys = await call(commands.phoneScheduleOverrides(host), { source: "phone", silent: true }).catch(() => null);
		if (keys) this.overrides = { ...this.overrides, [host]: keys };
	}
	/** 이 대화방에서 읽고 쓸 열쇠: 출연진에게 대화방 몫이 있으면 그것, 없으면 공통 */
	keyIn(kind: string, id: string, host: string | null | undefined): string | null {
		const key = scheduleKey(kind, id);
		if (!key || kind !== "cast" || !host) return key;
		const own = overrideKey(key, host);
		return this.overrides[host]?.includes(own) ? own : key;
	}
	/** 대화방 몫을 켜고 끄기 (화면 표시만 — 저장은 부르는 쪽) */
	markOverride(host: string, key: string, on: boolean) {
		const cur = (this.overrides[host] ?? []).filter((k) => k !== key);
		this.overrides = { ...this.overrides, [host]: on ? [...cur, key] : cur };
	}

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
