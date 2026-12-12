// 페르소나 흐름 (M52-6): 페르소나를 잠근(자물쇠) 대화로 가면 전역 페르소나도 그 페르소나로 바꾼다.
// 대화를 옮길 때만 본다 — 그 대화 안에서 사이드바로 바꾼 전역 페르소나는 그대로 둔다(AppShell).

type ConvLike = { personaId?: string | null; meta?: unknown };

/** 이 대화로 갈 때 전역 페르소나를 바꿀 id. 바꿀 것이 없으면 null */
export function lockedPersonaToFollow(c: ConvLike | null | undefined, current: string | null, exists: (id: string) => boolean): string | null {
	const id = c?.personaId;
	if (!id || id === current || !exists(id)) return null;
	// 캐릭터 폰 대화(주인이 캐릭터)는 페르소나가 폰 주인이 아니므로 따르지 않는다
	const owner = (c?.meta as { phone?: { owner?: { kind?: string } } } | null)?.phone?.owner;
	if (owner && owner.kind !== "persona") return null;
	return id;
}
