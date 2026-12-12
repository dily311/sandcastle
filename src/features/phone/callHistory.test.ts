import { expect, it } from "vitest";
import type { Message } from "$features/character/session.svelte";
import { callDuration, callMeta, callRecords, callTime } from "./callHistory";

const line = (id: string, callId?: string, assistant = false) => {
	const mark = { voiceCall: true, voiceCallId: callId ?? null };
	return { id, conversationId: "room", seq: Number(id), name: null, characterId: null, updatedAt: 0, role: assistant ? "assistant" : "user", createdAt: Number(id) * 1000, content: id, meta: assistant ? { info: mark } : mark } as Message;
};

it("연속으로 건 통화도 마지막 발화마다 한 건으로 구분하고 실제 종료 시각을 쓴다", () => {
	const records = callRecords([line("1", "a"), line("2", "a", true), line("3", "b"), line("4", "b", true)], {
		a: { startedAt: 100, endedAt: 2500 },
	});
	expect([...records.keys()]).toEqual(["2", "4"]);
	expect(records.get("2")).toMatchObject({ startedAt: 100, endedAt: 2500, messages: [{ id: "1" }, { id: "2" }] });
	expect(records.get("4")?.endedAt).toBe(4000);
});

it("예전 통화는 일반 메시지에서 끊고 답변 전 종료된 발화도 보존한다", () => {
	const plain = { ...line("3"), meta: null };
	expect(callMeta(plain)).toBeUndefined();
	const records = callRecords([line("1"), line("2", undefined, true), plain, line("4"), line("5", "new")]);
	expect([...records.keys()]).toEqual(["2", "4", "5"]);
	expect(records.get("5")?.messages).toHaveLength(1);
});

it("시각은 현지 24시간제, 경과 시간은 분과 초로 표시한다", () => {
	expect(callTime(new Date(2026, 11, 12, 10, 0).getTime())).toBe("10:00");
	expect(callTime(new Date(2026, 11, 13, 0, 3).getTime())).toBe("00:03");
	expect(callDuration(61)).toBe("01:01");
});

it("마지막 발화가 아닌 저장한 발신자와 첫 발화로 통화 방향을 정한다", () => {
	const calls = [line("1", "a"), line("2", "a", true), line("3", "b", true), line("4", "b")];
	const records = callRecords(calls);
	expect(records.get("2")?.caller).toBe("user");
	expect(records.get("4")?.caller).toBe("character");
	expect(callRecords(calls, { a: { caller: "character", startedAt: 100, endedAt: 3000 } }).get("2")?.caller).toBe("character");
});
