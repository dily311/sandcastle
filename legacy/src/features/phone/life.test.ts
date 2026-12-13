import { describe, expect, it } from "vitest";
import type { Message } from "$ipc/bindings";
import { arrivedAt, isHiddenReply } from "./life";

const msg = (role: string, info: Record<string, unknown> = {}) => ({ role, createdAt: 100, meta: { info } }) as unknown as Message;

describe("폰 생활감 (5-A-5)", () => {
	it("늦게 오는 답은 그 시각까지, 읽씹은 늘 숨김", () => {
		expect(isHiddenReply(msg("assistant", { deliverAt: 500 }), 400)).toBe(true);
		expect(isHiddenReply(msg("assistant", { deliverAt: 500 }), 500)).toBe(false);
		expect(isHiddenReply(msg("assistant", { seenOnly: true }), 9e9)).toBe(true);
		expect(isHiddenReply(msg("user", { seenOnly: true }), 0)).toBe(false);
		expect(isHiddenReply(msg("assistant"), 0)).toBe(false);
	});
	it("도착 시각은 보인 시각", () => {
		expect(arrivedAt(msg("assistant", { deliverAt: 500 }))).toBe(500);
		expect(arrivedAt(msg("assistant"))).toBe(100);
	});
});
