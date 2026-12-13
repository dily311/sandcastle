// 다인봇 출연진 (M46): 캐릭터 편집·대화 패널이 같이 쓰는 저장·삭제와 표시용 순수 함수
import type { AvatarFit } from "$ipc/bindings";
import type { CastMember_Serialize as CastMember, CastMemberInput_Deserialize as CastMemberInput } from "$ipc/bindings";
import { call, commands } from "$shared/ipc/client";
import { castStore } from "$features/character/castStore.svelte";

const src = { source: "cast" };

/** 이름은 말머리(`이름|감정:`)에 쓰여서 형식을 깨는 문자는 못 씀 (백엔드 cast.rs와 같음) */
export const isValidName = (name: string) => !!name.trim() && !/[|:：<>\n]/.test(name);

type Translate = (key: string, opts?: { values?: Record<string, string> }) => string;

/** 접힌 줄의 요약: 상시 / 키워드 / (키워드가 없으면) 이름으로 켜짐 */
export function castSummary(m: Pick<CastMember, "alwaysActive" | "keys" | "name" | "description">, t: Translate): string {
	if (!m.description.trim()) return t("cast.summaryNoDesc");
	if (m.alwaysActive) return t("cast.summaryAlways");
	return m.keys.length ? m.keys.join(" · ") : t("cast.summaryByName", { values: { name: m.name } });
}

/** 저장할 입력 (주인은 새로 만들 때만 쓰임) */
/** 출연진 아바타 위치·확대: DB에는 JSON 글로 (M48-8) */
export function castFit(v: string | null | undefined): AvatarFit | null {
	if (!v) return null;
	try {
		const f = JSON.parse(v) as AvatarFit;
		return typeof f === "object" && f ? f : null;
	} catch {
		return null;
	}
}

export function toInput(m: CastMember): CastMemberInput {
	return {
		id: m.id || null,
		characterId: m.characterId,
		conversationId: m.conversationId,
		name: m.name,
		description: m.description,
		avatar: m.avatar,
		avatarFit: m.avatarFit,
		color: m.color,
		status: m.status,
		alwaysActive: m.alwaysActive,
		keys: m.keys,
		aliases: m.aliases,
		enabled: m.enabled,
	};
}

export const castEditor = {
	async save(m: CastMember): Promise<CastMember> {
		const r = await call(commands.upsertCastMember(toInput(m)), src);
		castStore.forget();
		return r;
	},
	/** 새 출연진 (이름만) */
	async create(owner: { characterId?: string; conversationId?: string }, name: string): Promise<CastMember> {
		const r = await call(commands.upsertCastMember({ name, characterId: owner.characterId ?? null, conversationId: owner.conversationId ?? null }), src);
		castStore.forget();
		return r;
	},
	/** 지우면 같이 지워질 폰 대화 수 (확인 창에 보임, M47-5) */
	phoneChats(id: string): Promise<number> {
		return call(commands.countCastPhoneChats(id), { ...src, silent: true }).catch(() => 0);
	},
	async remove(id: string) {
		await call(commands.deleteCastMember(id), src);
		castStore.forget();
	},
};

/** 실리태번 카드를 가져온 뒤 "출연진으로 가져오기" 바로가기: 캐릭터 편집을 열면 출연진 칸으로 가서 가져오기 창을 연다 (한 번만) */
export const castImportRequest = $state<{ characterId: string | null }>({ characterId: null });
