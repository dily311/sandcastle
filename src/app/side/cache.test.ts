import { describe, expect, it } from "vitest";
import type { CacheDiagnosticV1_Serialize as Record } from "$/lib/bindings";
import { hitRate, judge, turnsOf } from "./cache";

const MINUTE = 60_000;
const reply = (at: number, cached: number | null, more: Partial<Record> = {}): Record => ({ id: String(at), storyId: "s", epoch: "1", prefixHash: "a", prefixTokens: 5000, dynamicTokens: 1000, actualCachedTokens: cached, cacheWriteTokens: null, breakReason: null, inputTokens: null, createdAtMs: String(at * MINUTE), ...more });
const next = { prefixHash: "a", minCacheTokens: 4096 };
const why = (records: Record[], now: number, preview = next) => {
	const { state, reasons } = judge(records, preview, now * MINUTE);
	return [state, ...reasons.map(r => r.key.replace("cache.", ""))];
};

describe("캐시가 왜 안 됐는지", () => {
	it("답이 없거나, 공급자가 알려 주지 않으면 아직 모른다", () => {
		expect(why([], 0)).toEqual(["idle", "noReply"]);
		expect(why([reply(1, null)], 1)).toEqual(["idle", "unreported"]);
	});
	it("쓰고 있으면 초록이고, 5분이 지나거나 앞부분이 바뀌면 다음 답을 미리 알린다", () => {
		expect(why([reply(1, 4000)], 2)).toEqual(["active", "hit"]);
		expect(why([reply(1, 4000)], 9)).toEqual(["broken", "expired"]);
		expect(why([reply(1, 4000)], 2, { ...next, prefixHash: "b" })).toEqual(["broken", "changedSince"]);
	});
	it("못 썼으면 짧아서인지, 바뀌어서인지, 오래돼서인지 말한다", () => {
		expect(why([reply(1, 0, { prefixTokens: 900 })], 1)).toEqual(["idle", "short", "first"]);
		expect(why([reply(3, 0, { prefixHash: "b" }), reply(1, 4000)], 3)).toEqual(["broken", "changed"]);
		expect(why([reply(20, 0), reply(1, 4000)], 20)).toEqual(["broken", "gap"]);
		expect(why([reply(2, 0), reply(1, 4000)], 2)).toEqual(["broken", "missed"]);
	});
	it("적중률은 입력 토큰으로 무게를 둔다", () => {
		const turns = turnsOf([reply(2, 20_996, { inputTokens: 24_193 }), reply(1, null)]);
		expect(turns).toEqual([{ id: "2", input: 24_193, cached: 20_996, fresh: 3197 }]);
		expect(Math.round(hitRate(turns) * 100)).toBe(87);
		expect(hitRate([])).toBe(0);
	});
});
