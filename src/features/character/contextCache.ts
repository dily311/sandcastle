import type { ContextUsage } from "$ipc/bindings";

/** idle = 아직 캐시를 쓴 적 없음(회색), active = 캐시를 쓰는 중(초록), broken = 쓰다가 끊김(빨강) */
export type CacheStatusState = "idle" | "active" | "broken";

/** implicit = 공급자가 알아서 캐싱(앱이 지점을 정하지 않음), explicit = 앱이 캐시 지점을 넣음(Claude 대화 응답) */
export type CacheKind = "implicit" | "explicit";

export interface CacheEvaluation {
  state: CacheStatusState;
  title: string;
  /** 어떤 캐싱인지 한 줄 (모델을 모르면 null) */
  kind: string | null;
  reasons: string[];
}

export type TranslateFn = (
  key: string,
  options?: {
    values?: Record<
      string,
      string | number | boolean | Date | null | undefined
    >;
  },
) => string;

export interface EvaluateContextCacheInput {
  usage: ContextUsage | null;
  model?: string | null;
  apiFormat?: string | null;
  baseUrl?: string | null;
  t: TranslateFn;
  /** 지금 시각 (ms, 시험용) */
  now?: number;
}

/** 공급자 자동 캐시가 남아 있다고 볼 시간. OpenAI·Gemini·Claude의 기본 캐시 수명이 5분 안팎이라 보수적으로 5분 */
export const CACHE_TTL_MS = 5 * 60_000;

type ProviderPolicy =
  | { kind: "auto"; minTokens: number }
  | { kind: "explicit"; minTokens: number }
  | { kind: "unsupported" }
  | { kind: "compatible" };

function resolvePolicy(
  format: string,
  url: string,
  rawModel: string,
): ProviderPolicy {
  const m = rawModel.toLowerCase();
  const slash = m.indexOf("/");
  const vendor = slash >= 0 ? m.slice(0, slash) : "";
  const bare = slash >= 0 ? m.slice(m.lastIndexOf("/") + 1) : m;

  // 1. Anthropic Claude (직접 연결 또는 OpenRouter anthropic/*)
  if (
    format === "claude" ||
    format === "anthropic" ||
    vendor === "anthropic" ||
    bare.startsWith("claude-")
  ) {
    // 앱이 대화 응답 요청에 지점을 넣는다. 최소 길이(모델마다 1024~4096, 가장 낮은 값)를 넘을 때 캐싱
    return { kind: "explicit", minTokens: 1024 };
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
      // Gemini 4는 공통 접두사 4,096토큰부터 암시적 캐싱만 지원한다.
      if (ver >= 4 && ver < 5) return { kind: "auto", minTokens: 4096 };
      if (ver >= 2.5) {
        return {
          kind: "auto",
          minTokens: bare.includes("flash") ? 1024 : 2048,
        };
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
  if (
    url.includes("api.deepseek.com") ||
    vendor === "deepseek" ||
    bare.startsWith("deepseek-")
  ) {
    return { kind: "auto", minTokens: 64 };
  }

  // 4. OpenAI 공식 엔드포인트 또는 OpenRouter openai/*
  const isOfficialOpenAi =
    !url ||
    url.includes("api.openai.com") ||
    (url.includes("openrouter.ai") &&
      (vendor === "openai" || /^(gpt-|chatgpt-|o1|o3|o4|codex)/.test(bare)));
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
    if (
      /^(gpt-4o|chatgpt-4o|gpt-4\.1|gpt-4\.5|gpt-[5-9]|o1|o3|o4|codex)/.test(
        bare,
      )
    ) {
      return { kind: "auto", minTokens: 1024 };
    }
    return { kind: "compatible" };
  }

  // 5. 그 외 OpenAI 호환 서버 / 프록시
  return { kind: "compatible" };
}

const KNOWN_PREFIX_PARTS = new Set([
  "preset",
  "world_info",
  "system_rules",
  "chat_images",
  "character",
  "persona",
  "examples",
  "summary",
  "memory_graph",
  "memory_profile",
  "memory",
  "sns_link",
  "system",
]);

function formatPrefixParts(parts: readonly string[], t: TranslateFn): string {
  return parts
    .map((part) => {
      if (part.startsWith("preset:")) {
        const name = part.slice("preset:".length).trim();
        const base = t("contextMeter.prefixParts.preset");
        return name ? `${base}(${name})` : base;
      }
      return KNOWN_PREFIX_PARTS.has(part)
        ? t(`contextMeter.prefixParts.${part}`)
        : part;
    })
    .join(", ");
}

export function evaluateContextCache({
  usage,
  model,
  apiFormat,
  baseUrl,
  t,
  now = Date.now(),
}: EvaluateContextCacheInput): CacheEvaluation {
  const fmt = (v: number) => v.toLocaleString();
  const idle = (
    reasons: string[],
    kind: string | null = null,
  ): CacheEvaluation => ({
    state: "idle",
    title: t("contextMeter.cacheIdle"),
    kind,
    reasons,
  });

  if (!usage || usage.used == null)
    return idle([t("contextMeter.cacheReasonNoPrompt")]);

  const format = (apiFormat ?? usage.apiFormat ?? "").trim().toLowerCase();
  const url = (baseUrl ?? usage.baseUrl ?? "").trim().toLowerCase();
  const effectiveModel = (model || usage.cache?.lastModel || "").trim();
  if (!effectiveModel || (!format && !url))
    return idle([t("contextMeter.cacheReasonNoModel")]);

  const normModel = (m: string) =>
    m
      .trim()
      .toLowerCase()
      .replace(/^models\//, "");
  const diag = usage.cache ?? null;
  const sameLastModel =
    !diag?.lastModel || normModel(diag.lastModel) === normModel(effectiveModel);
  const lastCached = sameLastModel ? (diag?.lastCachedTokens ?? null) : null;
  const hit = lastCached != null && lastCached > 0;
  // 캐시를 쓴 적이 있나: 직전 응답 또는 그 앞 응답 (모델이 바뀌었으면 새로 시작)
  const everHit = hit || (sameLastModel && !!diag?.hadEarlierHit);
  const prefix = diag ? diag.stablePrefixTokens : usage.system;
  const policy = resolvePolicy(format, url, effectiveModel);
  const kind = t(
    policy.kind === "explicit"
      ? "contextMeter.cacheKindExplicit"
      : "contextMeter.cacheKindImplicit",
  );

  // 모델·연결 때문에 캐시가 안 된다고 보는 이유 — 공급자가 적중을 알려 주면(프록시 등) 맞지 않으므로 적중이 없을 때만
  const modelBlockers: string[] = [];
  if (policy.kind === "unsupported")
    modelBlockers.push(
      t("contextMeter.cacheReasonUnsupportedModel", {
        values: { model: effectiveModel },
      }),
    );
  // 프롬프트 때문에 다음 요청이 캐시를 못 쓰는 이유 (길이·변하는 매크로)
  const blockers: string[] = [];
  if (diag?.hasVolatileTimeMacro)
    blockers.push(t("contextMeter.cacheReasonVolatileTime"));
  if (
    (policy.kind === "auto" || policy.kind === "explicit") &&
    prefix < policy.minTokens
  ) {
    const values = { prefix: fmt(prefix), min: fmt(policy.minTokens) };
    if (diag?.historyTruncated)
      blockers.push(
        t("contextMeter.cacheReasonHistoryOverflowShort", { values }),
      );
    else if (diag?.midChatInjection)
      blockers.push(t("contextMeter.cacheReasonMidInjectionShort", { values }));
    else blockers.push(t("contextMeter.cacheReasonBelowMin", { values }));
  }
  const notes: string[] = [];
  if (
    diag?.historyTruncated &&
    (policy.kind === "auto" || policy.kind === "explicit") &&
    prefix >= policy.minTokens
  )
    notes.push(
      t("contextMeter.cacheNoteHistoryTruncated", {
        values: { prefix: fmt(prefix) },
      }),
    );
  if (diag?.hasDynamicWiBeforeChat)
    notes.push(t("contextMeter.cacheNoteDynamicWi"));
  if (diag?.hasVarsInSystem)
    notes.push(t("contextMeter.cacheNoteVarsInSystem"));

  // 아직 시작 전: 캐시를 쓴 응답이 없음
  if (!everHit) {
    if (modelBlockers.length || blockers.length)
      return idle([...modelBlockers, ...blockers], kind);
    const reasons =
      policy.kind === "auto" || policy.kind === "explicit"
        ? [
            t("contextMeter.cacheReasonEligible", {
              values: { prefix: fmt(prefix), min: fmt(policy.minTokens) },
            }),
          ]
        : [t("contextMeter.cacheReasonCompatUnknown")];
    if (lastCached === 0 && usage.historyCount >= 4)
      reasons.push(t("contextMeter.cacheReasonZeroHit"));
    return idle([...reasons, ...notes], kind);
  }

  // 쓰던 캐시가 끊겼나: 직전 응답이 못 씀 / 시간이 지남 / 고정 앞부분이 바뀜 / 이제 캐시가 안 되는 설정
  const broken: string[] = [];
  if (!hit) {
    const missParts = diag?.lastMissChangedParts ?? [];
    const missGapMs = diag?.lastMissGapMs ?? null;
    if (missParts.length) {
      broken.push(
        t("contextMeter.cacheReasonMissAfterHitChanged", {
          values: { parts: formatPrefixParts(missParts, t) },
        }),
        ...modelBlockers,
      );
    } else if (missGapMs != null && missGapMs > CACHE_TTL_MS) {
      broken.push(
        t("contextMeter.cacheReasonMissAfterHitExpired", {
          values: { min: Math.max(1, Math.round(missGapMs / 60_000)) },
        }),
        ...modelBlockers,
      );
    } else {
      broken.push(t("contextMeter.cacheReasonMissAfterHit"), ...modelBlockers);
    }
  }
  const lastAt = diag?.lastResponseAt ?? null;
  if (hit && lastAt != null && now - lastAt > CACHE_TTL_MS)
    broken.push(
      t("contextMeter.cacheReasonExpired", {
        values: { min: CACHE_TTL_MS / 60_000 },
      }),
    );
  if (diag?.memoryStaticChanged) {
    const rawReason = diag.memoryCacheBreakReason || "snapshot_changed";
    const reasonLabel = t(`contextMeter.memoryStaticReason.${rawReason}`);
    broken.push(
      t("contextMeter.cacheReasonMemoryStaticChanged", {
        values: { reason: reasonLabel },
      }),
    );
  } else if (diag?.prefixChanged) {
    const changedParts = diag.prefixChangedParts ?? [];
    if (changedParts.length) {
      broken.push(
        t("contextMeter.cacheReasonPrefixChangedDetail", {
          values: { parts: formatPrefixParts(changedParts, t) },
        }),
      );
    } else {
      broken.push(t("contextMeter.cacheReasonPrefixChanged"));
    }
  }
  broken.push(...blockers);
  if (broken.length)
    return {
      state: "broken",
      title: t("contextMeter.cacheBroken"),
      kind,
      reasons: broken,
    };

  return {
    state: "active",
    title: t("contextMeter.cacheActive"),
    kind,
    reasons: [
      t("contextMeter.cacheReasonConfirmedHit", {
        values: { cached: fmt(lastCached ?? 0) },
      }),
      ...notes,
    ],
  };
}

/** 응답 한 개의 캐시 기록 (공급자가 알려 준 값) */
export interface CacheTurnStat {
  id: string;
  at: number | null;
  model: string | null;
  /** 전체 입력 토큰 (캐시분 포함). 공급자가 안 알려 주면 null */
  input: number | null;
  /** 캐시에서 읽은 토큰 */
  cached: number;
  /** 새로 캐시에 쓴 토큰 (Claude 등만) */
  write: number;
  /** 캐시 없이 새로 계산한 입력 토큰 (입력을 모르면 null) */
  fresh: number | null;
  /** 캐시 적중률 0~1 (입력을 모르면 null) */
  rate: number | null;
}

export interface CacheHistorySummary {
  turns: CacheTurnStat[];
  last: CacheTurnStat | null;
  /** 입력을 아는 응답들의 토큰 가중 적중률 (없으면 null) */
  avgRate: number | null;
  /** 최근 응답들이 캐시에서 읽은 토큰 합 */
  totalCached: number;
}

type CacheTurnInput = NonNullable<ContextUsage["cache"]>["recent"][number];

/** 최근 응답들의 캐시 기록을 표시용으로 정리한다. 캐시 정보가 하나도 없는 응답은 뺀다 */
export function summarizeCacheTurns(
  recent: readonly CacheTurnInput[] | null | undefined,
): CacheHistorySummary {
  const turns: CacheTurnStat[] = [];
  for (const r of recent ?? []) {
    if (
      r.inputTokens == null &&
      r.cachedTokens == null &&
      r.cacheWriteTokens == null
    )
      continue;
    const cached = r.cachedTokens ?? 0;
    const input = r.inputTokens ?? null;
    const fresh = input != null ? Math.max(0, input - cached) : null;
    turns.push({
      id: r.messageId,
      at: r.at ?? null,
      model: r.model ?? null,
      input,
      cached,
      write: r.cacheWriteTokens ?? 0,
      fresh,
      rate: input != null && input > 0 ? Math.min(1, cached / input) : null,
    });
  }
  let sumIn = 0;
  let sumCachedKnown = 0;
  for (const t of turns) {
    if (t.input == null || t.input <= 0) continue;
    sumIn += t.input;
    sumCachedKnown += Math.min(t.cached, t.input);
  }
  return {
    turns,
    last: turns.at(-1) ?? null,
    avgRate: sumIn > 0 ? sumCachedKnown / sumIn : null,
    totalCached: turns.reduce((a, t) => a + t.cached, 0),
  };
}
