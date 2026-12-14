<script lang="ts">
	import { _ } from "svelte-i18n";
	import type { ContextUsageData } from "./storyPanelApi";

	interface Props {
		usage: ContextUsageData | null;
		loading?: boolean;
		basis?: "current" | "last";
		draftTokens?: number;
	}

	let { usage, loading = false, basis = "current", draftTokens = 0 }: Props = $props();

	const hasSystemParts = $derived(
		Boolean(usage?.system && usage.systemParts && (usage.systemParts.worldInfo || usage.systemParts.plugins)),
	);
	const n = (v: number) => v.toLocaleString();
	const pct = (v: number) => (usage && usage.limit ? `${Math.min(100, (v / usage.limit) * 100)}%` : "0%");
	const total = $derived(usage?.used != null ? usage.used + usage.reserved + Math.max(0, draftTokens) : 0);
	const ratio = $derived(usage && usage.limit ? total / usage.limit : 0);
	const tone = $derived(ratio >= 0.95 ? "danger" : ratio >= 0.8 ? "warn" : "ok");
</script>

<div class="meter" aria-label={$_("contextMeter.aria")}>
	{#if loading && !usage}
		<p class="faint">{$_("contextMeter.loading")}</p>
	{:else if !usage}
		<p class="faint">{$_("contextMeter.loading")}</p>
	{:else if usage.used == null}
		<div class="bar"><i class="reserved" style:width={pct(usage.reserved)}></i></div>
		<p class="faint">
			{basis === "last" ? $_("contextMeter.notSentYet") : ""}{$_("contextMeter.limitLabel", {
				values: {
					val: usage.limit
						? $_("contextMeter.tokensUnit", { values: { count: n(usage.limit) } })
						: $_("contextMeter.unlimited"),
				},
			})}
		</p>
	{:else}
		<div class="nums">
			<b class={tone}>{n(total)}</b>
			<span>
				/ {usage.limit
					? $_("contextMeter.tokensUnit", { values: { count: n(usage.limit) } })
					: $_("contextMeter.unlimited")}
			</span>
			<em>{Math.round(ratio * 100)}%</em>
		</div>
		<div
			class="bar"
			role="img"
			aria-label={$_("contextMeter.barAria", {
				values: {
					system: usage.system,
					history: usage.history,
					reserved: usage.reserved,
					limit: usage.limit,
				},
			})}
		>
			{#if hasSystemParts && usage.systemParts}
				{#if usage.systemParts.base}<i class="part-base" style:width={pct(usage.systemParts.base)}></i>{/if}
				{#if usage.systemParts.worldInfo}<i class="part-world" style:width={pct(usage.systemParts.worldInfo)}></i>{/if}
				{#if usage.systemParts.plugins}<i class="part-plugins" style:width={pct(usage.systemParts.plugins)}></i>{/if}
			{:else}
				<i class="system" style:width={pct(usage.system)}></i>
			{/if}
			<i class="history" style:width={pct(usage.history)}></i>
			<i class="reserved" style:width={pct(usage.reserved)}></i>
		</div>
		<ul class="legend">
			{#if hasSystemParts && usage.systemParts}
				{#if usage.systemParts.base}
					<li><span class="dot part-base"></span>{$_("contextMeter.partBase", { values: { count: n(usage.systemParts.base) } })}</li>
				{/if}
				{#if usage.systemParts.worldInfo}
					<li><span class="dot part-world"></span>{$_("contextMeter.partWorldInfo", { values: { count: n(usage.systemParts.worldInfo) } })}</li>
				{/if}
				{#if usage.systemParts.plugins}
					<li><span class="dot part-plugins"></span>{$_("contextMeter.partPlugins", { values: { count: n(usage.systemParts.plugins) } })}</li>
				{/if}
			{:else}
				<li><span class="dot system"></span>{$_("contextMeter.legendSystem", { values: { count: n(usage.system) } })}</li>
			{/if}
			<li>
				<span class="dot history"></span>{$_("contextMeter.legendHistory", { values: { count: n(usage.history) } })}
				<small>{$_("contextMeter.legendMsgs", { values: { count: usage.historyCount } })}</small>
			</li>
			{#if usage.reserved}
				<li><span class="dot reserved"></span>{$_("contextMeter.legendReserved", { values: { count: n(usage.reserved) } })}</li>
			{/if}
		</ul>
		{#if usage.limit && ratio > 1}
			<p class="note">{$_("contextMeter.overLimitNote")}</p>
		{/if}
		{#if usage.cache}
			<div class="cache-box">
				<div class="cache-head">
					<span>프롬프트 캐시</span>
					<span class="cache-tag">Epoch #{usage.cache.epoch}</span>
				</div>
				<div class="cache-metrics">
					<span>Zone 1 고정 {n(usage.cache.stablePrefixTokens)} tok</span>
					<span>Zone 2 동적 {n(usage.cache.dynamicTokens)} tok</span>
					{#if usage.cache.lastCachedTokens != null}
						<span>직전 적중 {n(usage.cache.lastCachedTokens)} tok</span>
					{/if}
				</div>
				{#if usage.cache.memoryCacheBreakReason}
					<p class="cache-reason">캐시 주의: {usage.cache.memoryCacheBreakReason}</p>
				{/if}
			</div>
		{/if}
	{/if}
	<p class="faint small basis">
		{basis === "last" ? $_("contextMeter.basisLast") : $_("contextMeter.basisCurrent")}{usage?.presetName
			? $_("contextMeter.presetSuffix", { values: { name: usage.presetName } })
			: ""}
	</p>
</div>

<style>
	.meter {
		display: flex;
		flex-direction: column;
		gap: var(--space-2);
		font-size: var(--text-sm);
	}
	.nums {
		display: flex;
		align-items: baseline;
		gap: var(--space-1);
	}
	.nums b {
		font-size: var(--text-lg);
		font-variant-numeric: tabular-nums;
	}
	.nums span {
		color: var(--text-muted);
	}
	.nums em {
		margin-left: auto;
		font-style: normal;
		color: var(--text-muted);
		font-variant-numeric: tabular-nums;
	}
	.warn {
		color: var(--warning, #c98a1b);
	}
	.danger {
		color: var(--danger, #d9534f);
	}
	.bar {
		display: flex;
		height: 8px;
		border-radius: 4px;
		background: var(--bg-sunken);
		overflow: hidden;
	}
	.bar i {
		display: block;
		height: 100%;
	}
	.system {
		background: color-mix(in oklab, var(--accent) 55%, var(--text-faint));
	}
	.part-base {
		background: color-mix(in oklab, var(--accent) 55%, var(--text-faint));
	}
	.part-world {
		background: var(--info, #3b82f6);
	}
	.part-plugins {
		background: var(--warning, #c98a1b);
	}
	.history {
		background: var(--accent);
	}
	.reserved {
		background: repeating-linear-gradient(135deg, var(--border-strong) 0 3px, transparent 3px 6px);
	}
	.legend {
		list-style: none;
		margin: 0;
		padding: 0;
		display: flex;
		flex-wrap: wrap;
		gap: 2px var(--space-3);
		font-size: var(--text-xs);
		color: var(--text-muted);
	}
	.legend li {
		display: flex;
		align-items: center;
		gap: 5px;
	}
	.dot {
		width: 8px;
		height: 8px;
		border-radius: 2px;
	}
	.dot.system {
		background: color-mix(in oklab, var(--accent) 55%, var(--text-faint));
	}
	.dot.part-base {
		background: color-mix(in oklab, var(--accent) 65%, var(--text-faint));
	}
	.dot.part-world {
		background: var(--info);
	}
	.dot.part-plugins {
		background: var(--warning);
	}
	.dot.history {
		background: var(--accent);
	}
	.dot.reserved {
		background: repeating-linear-gradient(135deg, var(--border-strong) 0 3px, transparent 3px 6px);
	}
	.note {
		margin: 0;
		font-size: var(--text-xs);
		color: var(--text-muted);
	}
	p {
		margin: 0;
	}
	.small {
		font-size: var(--text-xs);
	}
	.cache-box {
		padding: var(--space-2);
		border: 1px solid var(--border);
		border-radius: var(--radius-xs);
		background: var(--surface-1);
		display: flex;
		flex-direction: column;
		gap: 4px;
		font-size: var(--text-xs);
	}
	.cache-head {
		display: flex;
		align-items: center;
		justify-content: space-between;
		color: var(--text);
		font-weight: 600;
	}
	.cache-tag {
		color: var(--accent-text);
		background: var(--accent-soft);
		padding: 1px 6px;
		border-radius: var(--radius-xs);
		font-variant-numeric: tabular-nums;
	}
	.cache-metrics {
		display: flex;
		flex-wrap: wrap;
		gap: 4px var(--space-2);
		color: var(--text-muted);
		font-variant-numeric: tabular-nums;
	}
	.cache-reason {
		color: var(--warning, #c98a1b);
	}
</style>
