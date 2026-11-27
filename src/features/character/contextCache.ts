import type { ContextUsage } from "$ipc/bindings";

export type CacheStatusState = "active" | "inactive" | "unknown";

export interface CacheEvaluation {
	state: CacheStatusState;
	title: string;
	reasons: string[];
}

export type TranslateFn = (
	key: string,
	options?: { values?: Record<string, string | number | boolean | Date | null | undefined> },
) => string;

export interface EvaluateContextCacheInput {
	usage: ContextUsage | null;
	model?: string | null;
	apiFormat?: string | null;
	baseUrl?: string | null;
	t: TranslateFn;
}

type ProviderPolicy =
	| { kind: "auto"; minTokens: number }
	| { kind: "claude_no_breakpoint" }
	| { kind: "unsupported" }
	| { kind: "compatible" };

function resolvePolicy(format: string, url: string, rawModel: string): ProviderPolicy {
	const m = rawModel.toLowerCase();
	const slash = m.indexOf("/");
	const vendor = slash >= 0 ? m.slice(0, slash) : "";
	const bare = slash >= 0 ? m.slice(m.lastIndexOf("/") + 1) : m;

	// 1. Anthropic Claude (직접 연결 또는 OpenRouter anthropic/*)
	if (format === "claude" || format === "anthropic" || vendor === "anthropic" || bare.startsWith("claude-")) {
		return { kind: "claude_no_breakpoint" };
	}

	// 2. Google Gemini / Vertex AI
	if (
		format === "gemini" ||
		format === "google" ||
		format === "vertexai" ||
		format === "vertex" ||
		vendor === "google" ||
		bare.startsWith("gemini-") ||
		bare.startsWith("gemma-")
	) {
		if (bare.startsWith("gemma-")) return { kind: "unsupported" };
		const verMatch = /^gemini-(\d+(?:\.\d+)?)/.exec(bare);
		if (verMatch) {
			const ver = Number.parseFloat(verMatch[1]);
			if (ver >= 2.5) {
				return { kind: "auto", minTokens: bare.includes("flash") ? 1024 : 2048 };
			}
			return { kind: "unsupported" };
		}
		// gemini-exp / gemini-latest 등 버전 숫자가 없는 최신 별칭
		if (bare.startsWith("gemini-")) {
			return { kind: "auto", minTokens: bare.includes("flash") ? 1024 : 2048 };
		}
		return { kind: "unsupported" };
	}

	// 3. DeepSeek (공식 API 또는 deepseek 모델)
	if (url.includes("api.deepseek.com") || vendor === "deepseek" || bare.startsWith("deepseek-")) {
		return { kind: "auto", minTokens: 64 };
	}

	// 4. OpenAI 공식 엔드포인트 또는 OpenRouter openai/*
	const isOfficialOpenAi =
		!url || url.includes("api.openai.com") || (url.includes("openrouter.ai") && (vendor === "openai" || /^(gpt-|chatgpt-|o1|o3|o4|codex)/.test(bare)));
	if (isOfficialOpenAi) {
		if (
			bare.startsWith("gpt-3.5") ||
			bare === "gpt-4" ||
			bare.startsWith("gpt-4-0") ||
			bare.startsWith("gpt-4-1106") ||
			bare.startsWith("gpt-4-turbo") ||
			bare.startsWith("gpt-4-vision") ||
			bare.startsWith("gpt-4-32k") ||
			bare === "gpt-4o-2024-05-13"
		) {
			return { kind: "unsupported" };
		}
		if (/^(gpt-4o|chatgpt-4o|gpt-4\.1|gpt-4\.5|gpt-[5-9]|o1|o3|o4|codex)/.test(bare)) {
			return { kind: "auto", minTokens: 1024 };
		}
		return { kind: "compatible" };
	}

	// 5. 그 외 OpenAI 호환 서버 / 프록시
	return { kind: "compatible" };
}

export function evaluateContextCache({ usage, model, apiFormat, baseUrl, t }: EvaluateContextCacheInput): CacheEvaluation {
	const fmt = (v: number) => v.toLocaleString();

	if (!usage || usage.used == null) {
		return {
			state: "unknown",
			title: t("contextMeter.cacheUnknown"),
			reasons: [t("contextMeter.cacheReasonNoPrompt")],
		};
	}

	const format = (apiFormat ?? usage.apiFormat ?? "").trim().toLowerCase();
	const url = (baseUrl ?? usage.baseUrl ?? "").trim().toLowerCase();
	const effectiveModel = (model || usage.cache?.lastModel || "").trim();

	if (!effectiveModel || (!format && !url)) {
		return {
			state: "unknown",
			title: t("contextMeter.cacheUnknown"),
			reasons: [t("contextMeter.cacheReasonNoModel")],
		};
	}

	const diag = usage.cache ?? null;
	const sameLastModel = !diag?.lastModel || diag.lastModel.toLowerCase() === effectiveModel.toLowerCase();
	const lastCached = sameLastModel ? (diag?.lastCachedTokens ?? null) : null;
	const prefix = diag ? diag.stablePrefixTokens : usage.system;
	const policy = resolvePolicy(format, url, effectiveModel);

	if (policy.kind === "claude_no_breakpoint") {
		if (lastCached != null && lastCached > 0 && !diag?.hasVolatileTimeMacro) {
			return {
				state: "active",
				title: t("contextMeter.cacheActive"),
				reasons: [t("contextMeter.cacheReasonConfirmedHit", { values: { cached: fmt(lastCached) } })],
			};
		}
		const reasons = [t("contextMeter.cacheReasonClaudeNoBreakpoint")];
		if (diag?.hasVolatileTimeMacro) reasons.push(t("contextMeter.cacheReasonVolatileTime"));
		return {
			state: "inactive",
			title: t("contextMeter.cacheInactive"),
			reasons,
		};
	}

	if (policy.kind === "unsupported") {
		if (lastCached != null && lastCached > 0 && !diag?.hasVolatileTimeMacro) {
			return {
				state: "active",
				title: t("contextMeter.cacheActive"),
				reasons: [t("contextMeter.cacheReasonConfirmedHit", { values: { cached: fmt(lastCached) } })],
			};
		}
		return {
			state: "inactive",
			title: t("contextMeter.cacheInactive"),
			reasons: [t("contextMeter.cacheReasonUnsupportedModel", { values: { model: effectiveModel } })],
		};
	}

	if (policy.kind === "compatible") {
		if (diag?.hasVolatileTimeMacro) {
			return {
				state: "inactive",
				title: t("contextMeter.cacheInactive"),
				reasons: [t("contextMeter.cacheReasonVolatileTime")],
			};
		}
		if (lastCached != null && lastCached > 0) {
			const reasons = [t("contextMeter.cacheReasonConfirmedHit", { values: { cached: fmt(lastCached) } })];
			if (diag?.hasDynamicWiBeforeChat) reasons.push(t("contextMeter.cacheNoteDynamicWi"));
			if (diag?.hasVarsInSystem) reasons.push(t("contextMeter.cacheNoteVarsInSystem"));
			return {
				state: "active",
				title: t("contextMeter.cacheActive"),
				reasons,
			};
		}
		if (lastCached === 0 && usage.historyCount >= 4) {
			return {
				state: "inactive",
				title: t("contextMeter.cacheInactive"),
				reasons: [t("contextMeter.cacheReasonZeroHit")],
			};
		}
		return {
			state: "unknown",
			title: t("contextMeter.cacheUnknown"),
			reasons: [t("contextMeter.cacheReasonCompatUnknown")],
		};
	}

	// policy.kind === "auto"
	const { minTokens } = policy;
	const failReasons: string[] = [];
	if (diag?.hasVolatileTimeMacro) {
		failReasons.push(t("contextMeter.cacheReasonVolatileTime"));
	}
	if (prefix < minTokens) {
		if (diag?.historyTruncated) {
			failReasons.push(
				t("contextMeter.cacheReasonHistoryOverflowShort", {
					values: { prefix: fmt(prefix), min: fmt(minTokens) },
				}),
			);
		} else if (diag?.midChatInjection) {
			failReasons.push(
				t("contextMeter.cacheReasonMidInjectionShort", {
					values: { prefix: fmt(prefix), min: fmt(minTokens) },
				}),
			);
		} else {
			failReasons.push(
				t("contextMeter.cacheReasonBelowMin", {
					values: { prefix: fmt(prefix), min: fmt(minTokens) },
				}),
			);
		}
	}

	if (failReasons.length > 0) {
		return {
			state: "inactive",
			title: t("contextMeter.cacheInactive"),
			reasons: failReasons,
		};
	}

	const reasons: string[] = [];
	if (lastCached != null && lastCached > 0) {
		reasons.push(t("contextMeter.cacheReasonConfirmedHit", { values: { cached: fmt(lastCached) } }));
	}
	reasons.push(
		t("contextMeter.cacheReasonEligible", {
			values: { prefix: fmt(prefix), min: fmt(minTokens) },
		}),
	);
	if (lastCached === 0 && usage.historyCount >= 4) {
		reasons.push(t("contextMeter.cacheReasonZeroHit"));
	}
	if (diag?.historyTruncated) {
		reasons.push(t("contextMeter.cacheNoteHistoryTruncated", { values: { prefix: fmt(prefix) } }));
	}
	if (diag?.hasDynamicWiBeforeChat) {
		reasons.push(t("contextMeter.cacheNoteDynamicWi"));
	}
	if (diag?.hasVarsInSystem) {
		reasons.push(t("contextMeter.cacheNoteVarsInSystem"));
	}

	return {
		state: "active",
		title: t("contextMeter.cacheActive"),
		reasons,
	};
}
