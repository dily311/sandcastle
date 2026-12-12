import { describe, expect, it } from "vitest";
import type { ContextCacheDiag, ContextUsage } from "$ipc/bindings";
import { CACHE_TTL_MS, evaluateContextCache, type TranslateFn } from "./contextCache";

const mockT: TranslateFn = (key, opts) => {
	const vals = opts?.values
		? Object.entries(opts.values)
				.map(([k, v]) => `${k}=${v}`)
				.join(",")
		: "";
	return vals ? `${key}(${vals})` : key;
};

const NOW = 10_000_000;

function makeUsage(overrides: Partial<ContextUsage> = {}, diagOverrides: Partial<ContextCacheDiag> | null = {}): ContextUsage {
	const cache: ContextCacheDiag | null =
		diagOverrides === null
			? null
			: {
					stablePrefixTokens: 1500,
					historyTruncated: false,
					midChatInjection: false,
					hasVolatileTimeMacro: false,
					hasDynamicWiBeforeChat: false,
					hasVarsInSystem: false,
					lastCachedTokens: null,
					lastModel: null,
					lastResponseAt: null,
					prefixChanged: false,
					prefixChangedParts: [],
					lastMissChangedParts: [],
					hadEarlierHit: false,
					memoryStaticChanged: false,
					memoryCacheBreakReason: null,
					recent: [],
					...diagOverrides,
				};
	return {
		used: 1800,
		system: 1200,
		systemParts: { worldInfo: 0, base: 1200, plugins: 0 },
		history: 600,
		historyCount: 4,
		unsummarizedDropped: 0,
		limit: 32768,
		reserved: 1024,
		presetId: "default",
		presetName: "Default",
		apiFormat: "openai",
		baseUrl: "https://api.openai.com/v1",
		plugins: [],
		memoryRecall: null,
		memoryGraphRecall: null,
		summary: null,
		cache,
		...overrides,
	};
}

const run = (usage: ContextUsage | null, model: string | null) => evaluateContextCache({ usage, model, t: mockT, now: NOW });
const has = (reasons: string[], key: string) => reasons.some((r) => r.startsWith(key));

describe("evaluateContextCache — 회색(시작 전) · 초록(쓰는 중) · 빨강(끊김)", () => {
	it.each(["argon", "carbon", "neon", "hydrogen"])("Vertex Gemini 4 %s는 전체 입력이 아니라 공통 앞부분 4096부터", (variant) => {
		const model = `models/gemini-4-${variant}`;
		const usage = { apiFormat: "vertexai", used: 8000 };
		const short = run(makeUsage(usage, { stablePrefixTokens: 4095 }), model);
		expect(has(short.reasons, "contextMeter.cacheReasonBelowMin")).toBe(true);
		const eligible = run(makeUsage(usage, { stablePrefixTokens: 4096 }), model);
		expect(has(eligible.reasons, "contextMeter.cacheReasonEligible")).toBe(true);
		expect(eligible.state).toBe("idle");
		expect(run(makeUsage(usage, { stablePrefixTokens: 4096, lastCachedTokens: 4096 }), model).state).toBe("active");
	});
	it("프롬프트·모델이 없으면 회색", () => {
		expect(run(null, "gpt-4o").state).toBe("idle");
		expect(run(makeUsage({ used: null }), "gpt-4o").reasons).toContain("contextMeter.cacheReasonNoPrompt");
		const noModel = evaluateContextCache({ usage: makeUsage({ apiFormat: null, baseUrl: null }), model: null, t: mockT });
		expect(noModel.state).toBe("idle");
		expect(noModel.reasons).toContain("contextMeter.cacheReasonNoModel");
	});

	it("캐시를 쓸 수 있는 길이여도 아직 쓴 응답이 없으면 회색 (예전에는 항상 초록이던 버그)", () => {
		const eligible = run(makeUsage({ apiFormat: "gemini" }, { stablePrefixTokens: 1500 }), "gemini-2.5-flash");
		expect(eligible.state).toBe("idle");
		expect(has(eligible.reasons, "contextMeter.cacheReasonEligible")).toBe(true);
		expect(eligible.kind).toBe("contextMeter.cacheKindImplicit");
	});

	it("직전 응답이 캐시를 썼고 수명 안이며 앞부분이 그대로면 초록", () => {
		const ok = run(makeUsage({}, { stablePrefixTokens: 1200, lastCachedTokens: 1024, lastModel: "gpt-4o", lastResponseAt: NOW - 60_000 }), "gpt-4o");
		expect(ok.state).toBe("active");
		expect(has(ok.reasons, "contextMeter.cacheReasonConfirmedHit")).toBe(true);
	});

	it("쓰던 캐시가 시간이 지나면 빨강", () => {
		const expired = run(makeUsage({}, { lastCachedTokens: 1024, lastModel: "gpt-4o", lastResponseAt: NOW - CACHE_TTL_MS - 1 }), "gpt-4o");
		expect(expired.state).toBe("broken");
		expect(has(expired.reasons, "contextMeter.cacheReasonExpired")).toBe(true);
	});

	it("쓰던 캐시가 고정 앞부분이 바뀌면 빨강", () => {
		const changed = run(makeUsage({}, { lastCachedTokens: 1024, lastModel: "gpt-4o", lastResponseAt: NOW, prefixChanged: true }), "gpt-4o");
		expect(changed.state).toBe("broken");
		expect(changed.reasons).toContain("contextMeter.cacheReasonPrefixChanged");

		const detail = run(
			makeUsage(
				{},
				{
					lastCachedTokens: 1024,
					lastModel: "gpt-4o",
					lastResponseAt: NOW,
					prefixChanged: true,
					prefixChangedParts: ["world_info", "preset:② 서술"],
				},
			),
			"gpt-4o",
		);
		expect(detail.state).toBe("broken");
		expect(has(detail.reasons, "contextMeter.cacheReasonPrefixChangedDetail")).toBe(true);
		expect(detail.reasons[0]).toContain("contextMeter.prefixParts.world_info");
		expect(detail.reasons[0]).toContain("② 서술");
	});

	it("고정 기억 스냅샷 변경으로 캐시가 깨지면 구체 사유를 표시한다", () => {
		const changed = run(
			makeUsage(
				{},
				{
					lastCachedTokens: 1024,
					lastModel: "gpt-4o",
					lastResponseAt: NOW,
					prefixChanged: true,
					memoryStaticChanged: true,
					memoryCacheBreakReason: "pinned_changed",
				},
			),
			"gpt-4o",
		);
		expect(changed.state).toBe("broken");
		expect(has(changed.reasons, "contextMeter.cacheReasonMemoryStaticChanged")).toBe(true);
		expect(changed.reasons).not.toContain("contextMeter.cacheReasonPrefixChanged");
	});

	it("앞에서 캐시를 쓰다가 직전 응답이 못 쓰면 빨강", () => {
		const miss = run(makeUsage({}, { lastCachedTokens: 0, lastModel: "gpt-4o", hadEarlierHit: true }), "gpt-4o");
		expect(miss.state).toBe("broken");
		expect(miss.reasons).toContain("contextMeter.cacheReasonMissAfterHit");

		const missByPart = run(
			makeUsage({}, { lastCachedTokens: 0, lastModel: "gpt-4o", hadEarlierHit: true, lastMissChangedParts: ["character"] }),
			"gpt-4o",
		);
		expect(missByPart.state).toBe("broken");
		expect(has(missByPart.reasons, "contextMeter.cacheReasonMissAfterHitChanged")).toBe(true);
		expect(missByPart.reasons[0]).toContain("contextMeter.prefixParts.character");

		const missByTtl = run(
			makeUsage({}, { lastCachedTokens: 0, lastModel: "gpt-4o", hadEarlierHit: true, lastMissGapMs: 7 * 60_000 }),
			"gpt-4o",
		);
		expect(missByTtl.state).toBe("broken");
		expect(has(missByTtl.reasons, "contextMeter.cacheReasonMissAfterHitExpired")).toBe(true);
	});

	it("쓰다가 설정 때문에 안 되게 되면(시각 매크로) 빨강, 처음부터면 회색", () => {
		const nowVolatile = run(makeUsage({}, { lastCachedTokens: 1024, lastModel: "gpt-4.1", lastResponseAt: NOW, hasVolatileTimeMacro: true }), "gpt-4.1");
		expect(nowVolatile.state).toBe("broken");
		expect(nowVolatile.reasons).toContain("contextMeter.cacheReasonVolatileTime");
		const neverCached = run(makeUsage({}, { stablePrefixTokens: 2500, hasVolatileTimeMacro: true }), "gpt-4.1");
		expect(neverCached.state).toBe("idle");
		expect(neverCached.reasons).toContain("contextMeter.cacheReasonVolatileTime");
	});

	it("모델을 바꾸면 캐시를 새로 시작한 것으로 본다 (회색)", () => {
		const switched = run(makeUsage({}, { lastCachedTokens: 0, lastModel: "gpt-4o", hadEarlierHit: true }), "gpt-4.1");
		expect(switched.state).toBe("idle");
	});

	it("모델별 최소 길이·지원 안 하는 모델은 회색으로 이유를 보여준다", () => {
		const proShort = run(makeUsage({ apiFormat: "gemini" }, { stablePrefixTokens: 1500 }), "gemini-2.5-pro");
		expect(proShort.state).toBe("idle");
		expect(has(proShort.reasons, "contextMeter.cacheReasonBelowMin")).toBe(true);
		const legacy = run(makeUsage({ apiFormat: "gemini" }, { stablePrefixTokens: 4000 }), "gemini-1.5-pro");
		expect(has(legacy.reasons, "contextMeter.cacheReasonUnsupportedModel")).toBe(true);
		const truncatedShort = run(makeUsage({}, { stablePrefixTokens: 500, historyTruncated: true }), "gpt-4.1");
		expect(has(truncatedShort.reasons, "contextMeter.cacheReasonHistoryOverflowShort")).toBe(true);
		const midInjectShort = run(makeUsage({}, { stablePrefixTokens: 700, midChatInjection: true }), "gpt-4.1");
		expect(has(midInjectShort.reasons, "contextMeter.cacheReasonMidInjectionShort")).toBe(true);
	});

	it("Claude는 앱이 캐시 지점을 넣으므로 명시적 캐싱으로 보고, 적중을 받으면 초록", () => {
		const direct = run(makeUsage({ apiFormat: "claude", baseUrl: "https://api.anthropic.com" }, { stablePrefixTokens: 3000 }), "claude-sonnet-4-5");
		expect(direct.state).toBe("idle");
		expect(direct.kind).toBe("contextMeter.cacheKindExplicit");
		expect(has(direct.reasons, "contextMeter.cacheReasonEligible")).toBe(true);
		const short = run(makeUsage({ apiFormat: "claude" }, { stablePrefixTokens: 500 }), "claude-sonnet-4-5");
		expect(has(short.reasons, "contextMeter.cacheReasonBelowMin")).toBe(true);
		const hit = run(
			makeUsage({ apiFormat: "claude", baseUrl: "https://my-proxy.example.com" }, { stablePrefixTokens: 3000, lastCachedTokens: 2048, lastModel: "claude-sonnet-4-5", lastResponseAt: NOW }),
			"claude-sonnet-4-5",
		);
		expect(hit.state).toBe("active");
	});

	it("호환 서버는 적중이 확인되기 전까지 회색", () => {
		const unknownCompat = run(makeUsage({ apiFormat: "openai", baseUrl: "http://localhost:8000/v1", historyCount: 2 }, { lastCachedTokens: 0 }), "qwen2.5-72b");
		expect(unknownCompat.state).toBe("idle");
		expect(unknownCompat.reasons).toContain("contextMeter.cacheReasonCompatUnknown");
		const zeroMultiTurn = run(makeUsage({ apiFormat: "openai", baseUrl: "http://localhost:8000/v1", historyCount: 6 }, { lastCachedTokens: 0 }), "qwen2.5-72b");
		expect(zeroMultiTurn.state).toBe("idle");
		expect(zeroMultiTurn.reasons).toContain("contextMeter.cacheReasonZeroHit");
	});
});
