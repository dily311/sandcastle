// 폰 생활감 (5-A-5, ADR-036): 늦게 오는 답(deliverAt)·읽씹(seenOnly)은 그때까지 화면에 없다.
import type { Message } from "$ipc/bindings";

export type LifeInfo = { deliverAt?: number; readAt?: number; seenOnly?: boolean };

export const lifeOf = (m: Message): LifeInfo => ((m.meta as { info?: LifeInfo } | null)?.info ?? {}) as LifeInfo;

/** 지금(now) 화면에 보이지 않아야 하는 응답인가 */
export function isHiddenReply(m: Message, now: number): boolean {
	if (m.role !== "assistant") return false;
	const i = lifeOf(m);
	return !!i.seenOnly || (typeof i.deliverAt === "number" && i.deliverAt > now);
}

/** 메시지가 도착한 시각 (늦게 온 답은 보인 시각) */
export const arrivedAt = (m: Message): number => lifeOf(m).deliverAt ?? m.createdAt;
