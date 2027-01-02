import type { CacheDiagnosticV1_Serialize as Record, PromptPreviewV1 as Preview } from "$/lib/bindings";
import type { TextKey } from "$/i18n/index.svelte";

/** Providers keep a cache for about this long after the last use. */
export const LIFETIME = 5 * 60_000;

export interface Turn {
	id: string;
	input: number;
	cached: number;
	fresh: number;
}
/** Replies the provider reported on, oldest first. */
export function turnsOf(records: Record[]): Turn[] {
	return records
		.filter(r => r.actualCachedTokens !== null)
		.map(r => {
			const cached = r.actualCachedTokens!;
			const input = Math.max(cached, r.inputTokens ?? r.prefixTokens + r.dynamicTokens);
			return { id: r.id, input, cached, fresh: input - cached };
		})
		.reverse();
}
export function hitRate(turns: Turn[]): number {
	const input = turns.reduce((n, t) => n + t.input, 0);
	return input ? turns.reduce((n, t) => n + t.cached, 0) / input : 0;
}

export interface Verdict {
	state: "idle" | "active" | "broken";
	reasons: { key: TextKey; values?: { [name: string]: number } }[];
}
/** Whether the cache works, and if not, why. `records` are newest first. */
export function judge(records: Record[], preview: Pick<Preview, "prefixHash" | "minCacheTokens">, now: number): Verdict {
	const [last, before] = records;
	if (!last) return { state: "idle", reasons: [{ key: "cache.noReply" }] };
	const minutes = (ms: number) => Math.max(1, Math.round(ms / 60_000));
	const short = last.prefixTokens < preview.minCacheTokens;
	const tooShort = { key: "cache.short", values: { prefix: last.prefixTokens, min: preview.minCacheTokens } } as const;
	if (last.actualCachedTokens === null) return { state: "idle", reasons: [{ key: "cache.unreported" }, ...(short ? [tooShort] : [])] };

	if (last.actualCachedTokens > 0) {
		const reasons: Verdict["reasons"] = [];
		if (preview.prefixHash !== last.prefixHash) reasons.push({ key: "cache.changedSince" });
		const idle = now - Number(last.createdAtMs);
		if (idle > LIFETIME) reasons.push({ key: "cache.expired", values: { minutes: minutes(idle) } });
		return reasons.length ? { state: "broken", reasons } : { state: "active", reasons: [{ key: "cache.hit", values: { cached: last.actualCachedTokens } }] };
	}
	const reasons: Verdict["reasons"] = [];
	if (short) reasons.push(tooShort);
	if (!before) reasons.push({ key: "cache.first" });
	else {
		if (before.prefixHash !== last.prefixHash) reasons.push({ key: "cache.changed" });
		const gap = Number(last.createdAtMs) - Number(before.createdAtMs);
		if (gap > LIFETIME) reasons.push({ key: "cache.gap", values: { minutes: minutes(gap) } });
	}
	if (!reasons.length) reasons.push({ key: "cache.missed" });
	return { state: records.some(r => (r.actualCachedTokens ?? 0) > 0) ? "broken" : "idle", reasons };
}
