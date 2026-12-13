<script lang="ts">
	import { _ } from "svelte-i18n";
	// 최근 AI 응답들의 프롬프트 캐시 기록: 응답마다 캐시 읽기 / 캐시 쓰기 / 새로 계산 막대 + 직전 응답 숫자
	import type { CacheHistorySummary, CacheTurnStat } from "./contextCache";

	let { summary }: { summary: CacheHistorySummary } = $props();

	const n = (v: number) => v.toLocaleString();
	const pctText = (r: number | null) => (r == null ? "—" : `${Math.round(r * 100)}%`);
	/** 막대 높이 기준: 입력을 알면 입력, 모르면 캐시 읽기+쓰기 */
	const size = (t: CacheTurnStat) => t.input ?? t.cached + t.write;
	const max = $derived(Math.max(1, ...summary.turns.map(size)));
	const h = (v: number) => `${(v / max) * 100}%`;
	function segs(t: CacheTurnStat) {
		const total = size(t);
		const cached = Math.min(t.cached, total);
		const write = Math.min(t.write, Math.max(0, total - cached));
		return { cached, write, rest: Math.max(0, total - cached - write) };
	}
	function title(t: CacheTurnStat): string {
		const parts = [];
		if (t.input != null) parts.push($_("contextMeter.cacheHist.input", { values: { count: n(t.input) } }));
		parts.push($_("contextMeter.cacheHist.read", { values: { count: n(t.cached), rate: pctText(t.rate) } }));
		if (t.write) parts.push($_("contextMeter.cacheHist.write", { values: { count: n(t.write) } }));
		if (t.fresh != null) parts.push($_("contextMeter.cacheHist.fresh", { values: { count: n(t.fresh) } }));
		const when = t.at ? new Date(t.at).toLocaleTimeString([], { hour: "2-digit", minute: "2-digit" }) : "";
		return [when, t.model, parts.join(" · ")].filter(Boolean).join("\n");
	}
	const last = $derived(summary.last);
</script>

<details class="hist">
	<summary class="head">
		<span>{$_("contextMeter.cacheHist.title")}</span>
		{#if summary.avgRate != null}
			<b>{pctText(summary.avgRate)}</b>
			<small>{$_("contextMeter.cacheHist.avg", { values: { count: summary.turns.length } })}</small>
		{/if}
	</summary>
	<div class="body">
	<div class="bars" role="img" aria-label={$_("contextMeter.cacheHist.barsAria", { values: { count: summary.turns.length, rate: pctText(summary.avgRate) } })}>
		{#each summary.turns as t (t.id)}
			{@const s = segs(t)}
			<div class="col" title={title(t)} style:height={h(size(t))}>
				{#if s.rest}<i class="fresh" style:flex-grow={s.rest}></i>{/if}
				{#if s.write}<i class="write" style:flex-grow={s.write}></i>{/if}
				{#if s.cached}<i class="read" style:flex-grow={s.cached}></i>{/if}
			</div>
		{/each}
	</div>
	<ul class="legend">
		<li><span class="dot read"></span>{$_("contextMeter.cacheHist.legendRead")}</li>
		{#if summary.turns.some((t) => t.write)}<li><span class="dot write"></span>{$_("contextMeter.cacheHist.legendWrite")}</li>{/if}
		<li><span class="dot fresh"></span>{$_("contextMeter.cacheHist.legendFresh")}</li>
	</ul>
	{#if last}
		<p class="line">
			{$_("contextMeter.cacheHist.lastLabel")}
			{#if last.input != null}{$_("contextMeter.cacheHist.input", { values: { count: n(last.input) } })} ·{/if}
			{$_("contextMeter.cacheHist.read", { values: { count: n(last.cached), rate: pctText(last.rate) } })}
			{#if last.write}· {$_("contextMeter.cacheHist.write", { values: { count: n(last.write) } })}{/if}
			{#if last.fresh != null}· {$_("contextMeter.cacheHist.fresh", { values: { count: n(last.fresh) } })}{/if}
		</p>
		{#if last.input == null}
			<p class="line faint">{$_("contextMeter.cacheHist.noInput")}</p>
		{/if}
	{/if}
	</div>
</details>

<style>
	.hist {
		margin-top: var(--space-2);
		padding-top: var(--space-2);
		border-top: 1px solid var(--border);
		font-size: var(--text-xs);
		color: var(--text-muted);
	}
	.head {
		display: flex;
		align-items: baseline;
		gap: var(--space-1);
		cursor: pointer;
		list-style: none;
	}
	.head::-webkit-details-marker {
		display: none;
	}
	.head::before {
		content: "▸";
		color: var(--text-faint);
		transition: transform 0.15s;
	}
	.hist[open] > .head::before {
		transform: rotate(90deg);
	}
	.head:focus-visible {
		outline: 2px solid var(--accent);
		outline-offset: 2px;
		border-radius: var(--radius-sm, 4px);
	}
	.body {
		display: flex;
		flex-direction: column;
		gap: var(--space-1);
		margin-top: var(--space-1);
	}
	.head b {
		margin-left: auto;
		color: var(--text);
		font-variant-numeric: tabular-nums;
	}
	.bars {
		display: flex;
		align-items: flex-end;
		gap: 3px;
		height: 40px;
	}
	.col {
		flex: 1 1 0;
		max-width: 22px;
		min-height: 2px;
		display: flex;
		flex-direction: column;
		border-radius: 2px;
		overflow: hidden;
		background: var(--bg-sunken);
	}
	.col i,
	.dot {
		display: block;
	}
	.col i {
		flex-basis: 0;
		min-height: 1px;
	}
	.read {
		background: var(--success, #22c55e);
	}
	.write {
		background: color-mix(in oklab, var(--accent) 70%, transparent);
	}
	.fresh {
		background: var(--border-strong);
	}
	.legend {
		display: flex;
		flex-wrap: wrap;
		gap: 2px var(--space-3);
		margin: 0;
		padding: 0;
		list-style: none;
	}
	.legend li {
		display: flex;
		align-items: center;
		gap: 4px;
	}
	.dot {
		width: 8px;
		height: 8px;
		border-radius: 2px;
	}
	.line {
		margin: 0;
		font-variant-numeric: tabular-nums;
	}
	.faint {
		color: var(--text-faint);
	}
</style>
