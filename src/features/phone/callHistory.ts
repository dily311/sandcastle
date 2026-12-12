import type { Message } from "$features/character/session.svelte";

export type Caller = "user" | "character";

type CallMeta = { callInvite?: boolean; voiceCall?: boolean; voiceCallId?: string };
export interface CallTimes {
	caller?: Caller;
	startedAt: number;
	endedAt: number;
}
export interface CallRecord extends CallTimes {
	id: string;
	caller: Caller;
	messages: Message[];
	missed: boolean;
}

export function callMeta(message: Message): CallMeta | undefined {
	const meta = message.meta as (CallMeta & { info?: CallMeta }) | null;
	if (meta?.voiceCall === true) return meta;
	if (meta?.info?.voiceCall === true) return meta.info;
}

export function callTime(at: number) {
	const d = new Date(at);
	return [d.getHours(), d.getMinutes()].map(n => String(n).padStart(2, "0")).join(":");
}

export function callDuration(seconds: number) {
	return [Math.floor(seconds / 60), seconds % 60].map(n => String(n).padStart(2, "0")).join(":");
}

/** 발화는 원래 순서대로 보존하고 목록에는 각 통화의 마지막 발화 자리에만 버튼을 둔다. */
export function callRecords(messages: readonly Message[], times: Record<string, CallTimes> = {}) {
	const records = new Map<string, CallRecord & { lastId: string }>();
	let legacy: string | undefined;
	for (const m of messages) {
		const meta = callMeta(m);
		if (!meta || meta.voiceCallId) legacy = undefined;
		if (!meta) continue;
		// M114에는 통화 번호가 없으므로 연속된 통화 발화까지만 묶는다.
		const id = meta.voiceCallId || (legacy ??= "legacy-" + m.id);
		let record = records.get(id);
		if (!record) {
			record = {
				id, messages: [], missed: false, lastId: m.id,
				caller: times[id]?.caller ?? (m.role === "user" ? "user" : "character"),
				startedAt: times[id]?.startedAt ?? m.createdAt,
				endedAt: m.createdAt,
			};
			records.set(id, record);
		}
		if (!meta.callInvite) record.messages.push(m);
		record.missed = !record.messages.length && !times[id];
		record.endedAt = times[id]?.endedAt ?? m.createdAt;
		record.lastId = m.id;
	}
	return new Map([...records.values()].map(r => [r.lastId, r]));
}
