import { describe, expect, it } from "vitest";
import type { ContextCacheDiag, ContextUsage } from "$ipc/bindings";
import { evaluateContextCache, type TranslateFn } from "./contextCache";

const mockT: TranslateFn = (key, opts) => {
	const vals = opts?.values
		? Object.entries(opts.values)
				.map(([k, v]) => `${k}=${v}`)
				.join(",")
		: "";
	return vals ? `${key}(${vals})` : key;
};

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
					...diagOverrides,
				};
	return {
		used: 1800,
		system: 1200,
		history: 600,
		historyCount: 4,
		limit: 32768,
		reserved: 1024,
		presetId: "default",
		presetName: "Default",
		apiFormat: "openai",
		baseUrl: "https://api.openai.com/v1",
		plugins: [],
		memoryRecall: null,
		summary: null,
		cache,
		...overrides,
	};
}

describe("evaluateContextCache", () => {
	it("returns unknown (gray) when usage or prompt is missing", () => {
		const res = evaluateContextCache({ usage: null, model: "gpt-4o", t: mockT });
		expect(res.state).toBe("unknown");
		expect(res.reasons).toContain("contextMeter.cacheReasonNoPrompt");

		const resNoUsed = evaluateContextCache({ usage: makeUsage({ used: null }), model: "gpt-4o", t: mockT });
		expect(resNoUsed.state).toBe("unknown");
		expect(resNoUsed.reasons).toContain("contextMeter.cacheReasonNoPrompt");
	});

	it("returns unknown (gray) when model or API connection is missing", () => {
		const res = evaluateContextCache({ usage: makeUsage({ apiFormat: null, baseUrl: null }), model: null, t: mockT });
		expect(res.state).toBe("unknown");
		expect(res.reasons).toContain("contextMeter.cacheReasonNoModel");
	});

	it("marks OpenAI gpt-4o active (green) when prefix >= 1024 and inactive (red) when below 1024", () => {
		const ok = evaluateContextCache({
			usage: makeUsage({}, { stablePrefixTokens: 1200, lastCachedTokens: 1024, lastModel: "gpt-4o" }),
			model: "gpt-4o",
			t: mockT,
		});
		expect(ok.state).toBe("active");
		expect(ok.reasons.some((r) => r.startsWith("contextMeter.cacheReasonConfirmedHit"))).toBe(true);

		const short = evaluateContextCache({
			usage: makeUsage({}, { stablePrefixTokens: 600 }),
			model: "gpt-4o",
			t: mockT,
		});
		expect(short.state).toBe("inactive");
		expect(short.reasons.some((r) => r.startsWith("contextMeter.cacheReasonBelowMin"))).toBe(true);
	});

	it("distinguishes Gemini 2.5 Flash (1024) vs Pro (2048) thresholds and older Gemini 1.5", () => {
		const flashOk = evaluateContextCache({
			usage: makeUsage({ apiFormat: "gemini", baseUrl: "https://generativelanguage.googleapis.com/v1beta" }, { stablePrefixTokens: 1500 }),
			model: "gemini-2.5-flash",
			t: mockT,
		});
		expect(flashOk.state).toBe("active");

		const proShort = evaluateContextCache({
			usage: makeUsage({ apiFormat: "gemini", baseUrl: "https://generativelanguage.googleapis.com/v1beta" }, { stablePrefixTokens: 1500 }),
			model: "gemini-2.5-pro",
			t: mockT,
		});
		expect(proShort.state).toBe("inactive");
		expect(proShort.reasons.some((r) => r.startsWith("contextMeter.cacheReasonBelowMin"))).toBe(true);

		const legacy = evaluateContextCache({
			usage: makeUsage({ apiFormat: "gemini", baseUrl: "https://generativelanguage.googleapis.com/v1beta" }, { stablePrefixTokens: 4000 }),
			model: "gemini-1.5-pro",
			t: mockT,
		});
		expect(legacy.state).toBe("inactive");
		expect(legacy.reasons.some((r) => r.startsWith("contextMeter.cacheReasonUnsupportedModel"))).toBe(true);
	});

	it("marks Anthropic Claude inactive without breakpoints unless proxy reports cache hits", () => {
		const direct = evaluateContextCache({
			usage: makeUsage({ apiFormat: "claude", baseUrl: "https://api.anthropic.com" }, { stablePrefixTokens: 3000 }),
			model: "claude-sonnet-4-5",
			t: mockT,
		});
		expect(direct.state).toBe("inactive");
		expect(direct.reasons).toContain("contextMeter.cacheReasonClaudeNoBreakpoint");

		const proxyHit = evaluateContextCache({
			usage: makeUsage(
				{ apiFormat: "claude", baseUrl: "https://my-proxy.example.com" },
				{ stablePrefixTokens: 3000, lastCachedTokens: 2048, lastModel: "claude-sonnet-4-5" },
			),
			model: "claude-sonnet-4-5",
			t: mockT,
		});
		expect(proxyHit.state).toBe("active");
	});

	it("explains volatile time macros, sliding window truncation, and mid-chat injection", () => {
		const volatileTime = evaluateContextCache({
			usage: makeUsage({}, { stablePrefixTokens: 2500, hasVolatileTimeMacro: true }),
			model: "gpt-4.1",
			t: mockT,
		});
		expect(volatileTime.state).toBe("inactive");
		expect(volatileTime.reasons).toContain("contextMeter.cacheReasonVolatileTime");

		const truncatedShort = evaluateContextCache({
			usage: makeUsage({}, { stablePrefixTokens: 500, historyTruncated: true }),
			model: "gpt-4.1",
			t: mockT,
		});
		expect(truncatedShort.state).toBe("inactive");
		expect(truncatedShort.reasons.some((r) => r.startsWith("contextMeter.cacheReasonHistoryOverflowShort"))).toBe(true);

		const midInjectShort = evaluateContextCache({
			usage: makeUsage({}, { stablePrefixTokens: 700, midChatInjection: true }),
			model: "gpt-4.1",
			t: mockT,
		});
		expect(midInjectShort.state).toBe("inactive");
		expect(midInjectShort.reasons.some((r) => r.startsWith("contextMeter.cacheReasonMidInjectionShort"))).toBe(true);
	});

	it("handles third-party OpenAI-compatible servers as unknown until telemetry confirms hit or multi-turn miss", () => {
		const unknownCompat = evaluateContextCache({
			usage: makeUsage({ apiFormat: "openai", baseUrl: "http://localhost:8000/v1", historyCount: 2 }, { lastCachedTokens: 0 }),
			model: "qwen2.5-72b",
			t: mockT,
		});
		expect(unknownCompat.state).toBe("unknown");
		expect(unknownCompat.reasons).toContain("contextMeter.cacheReasonCompatUnknown");

		const zeroMultiTurn = evaluateContextCache({
			usage: makeUsage({ apiFormat: "openai", baseUrl: "http://localhost:8000/v1", historyCount: 6 }, { lastCachedTokens: 0 }),
			model: "qwen2.5-72b",
			t: mockT,
		});
		expect(zeroMultiTurn.state).toBe("inactive");
		expect(zeroMultiTurn.reasons).toContain("contextMeter.cacheReasonZeroHit");
	});
});
