import { expect, it } from "vitest";
import { IncomingCalls } from "./incoming.svelte";
import { callRecords } from "./callHistory";
import type { Message } from "$features/character/session.svelte";

const invite = () => ({ conversationId: "room", callId: "call", expiresAt: Date.now() + 30_000 });

it("수락한 전화는 해당 대화방에서 한 번만 시작한다", () => {
	const calls = new IncomingCalls();
	calls.offer(invite());
	calls.offer({ ...invite(), callId: "other" });
	expect(calls.take("room")).toBeUndefined();
	expect(calls.accept("other")).toBe(false);
	expect(calls.accept("call")).toBe(true);
	expect(calls.take("another")).toBeUndefined();
	expect(calls.take("room")).toBe("call");
	expect(calls.take("room")).toBeUndefined();
});

it("통화 중이거나 거절하거나 만료된 전화로는 첫 인사를 시작하지 않는다", () => {
	const calls = new IncomingCalls();
	calls.active = true;
	calls.offer(invite());
	expect(calls.ringing).toBeNull();
	calls.active = false;
	calls.offer({ ...invite(), expiresAt: Date.now() - 1 });
	expect(calls.ringing).toBeNull();
	calls.offer(invite());
	calls.dismiss("call");
	expect(calls.accept("call")).toBe(false);
	expect(calls.take("room")).toBeUndefined();
});

it("부재중 표시는 실제 발화와 같은 기록에 묶이고 빈 발화가 남지 않는다", () => {
	const ring: Message = {
		id: "marker", conversationId: "room", seq: 1, role: "assistant", content: "", createdAt: 10, updatedAt: 10, name: null, characterId: null,
		meta: { hidden: true, info: { voiceCall: true, voiceCallId: "call", proactive: true, callInvite: true } },
	};
	const reply: Message = { ...ring, id: "hello", content: "여보세요?", meta: { info: { voiceCall: true, voiceCallId: "call" } } };
	expect(callRecords([ring]).get("marker")).toMatchObject({ missed: true, messages: [], caller: "character" });
	const records = callRecords([ring, reply], { call: { caller: "character", startedAt: 12, endedAt: 50 } });
	expect(records.size).toBe(1);
	expect(records.get("hello")).toMatchObject({ missed: false, messages: [reply], caller: "character", startedAt: 12, endedAt: 50 });
});
