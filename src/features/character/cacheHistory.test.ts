import { describe, expect, it } from "vitest";
import { summarizeCacheTurns } from "./contextCache";

const turn = (id: string, inputTokens: number | null, cachedTokens: number | null, cacheWriteTokens: number | null = null) => ({
	messageId: id,
	at: 1,
	model: "m",
	inputTokens,
	cachedTokens,
	cacheWriteTokens,
});

describe("summarizeCacheTurns", () => {
	it("최근 응답의 적중률·새로 계산한 토큰을 낸다", () => {
		const s = summarizeCacheTurns([turn("a", 1000, 0, 800), turn("b", 1200, 900)]);
		expect(s.turns).toHaveLength(2);
		expect(s.last).toMatchObject({ id: "b", fresh: 300, rate: 0.75 });
		expect(s.turns[0]).toMatchObject({ write: 800, rate: 0 });
		// 토큰 가중: 900 / 2200
		expect(s.avgRate).toBeCloseTo(900 / 2200);
		expect(s.totalCached).toBe(900);
	});

	it("입력을 모르는 응답은 적중률을 비우고, 캐시 정보가 전혀 없는 응답은 뺀다", () => {
		const s = summarizeCacheTurns([turn("old", null, null), turn("x", null, 512)]);
		expect(s.turns.map((t) => t.id)).toEqual(["x"]);
		expect(s.last).toMatchObject({ input: null, fresh: null, rate: null, cached: 512 });
		expect(s.avgRate).toBeNull();
	});

	it("기록이 없으면 빈 요약", () => {
		expect(summarizeCacheTurns(undefined)).toEqual({ turns: [], last: null, avgRate: null, totalCached: 0 });
	});
});
