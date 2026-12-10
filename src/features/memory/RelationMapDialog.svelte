<script lang="ts">
	// 관계도 스냅샷 (M60): 요약 조각마다 받은 인물 관계를 조각 단위로 넘겨 본다.
	// 왼쪽 원 그림(결은 색과 선 모양 둘 다로), 오른쪽 목록(말 전체·새로/바뀜 표시·사라진 관계).
	import { _ } from "svelte-i18n";
	import { ChevronLeft, ChevronRight } from "@lucide/svelte";
	import type { Relation, SummaryChunk_Serialize } from "$ipc/bindings";
	import { Badge, Dialog, IconButton } from "$shared/ui";
	import { dropped, layout, nodeOrder, type Tone } from "./relationMap";

	interface Props {
		open: boolean;
		/** 관계도가 있는 조각들 (차례대로) */
		chunks: readonly SummaryChunk_Serialize[];
		/** 처음 보여줄 조각 id (없으면 마지막) */
		startId?: string | null;
		onopen?: (messageId: string) => void;
	}
	let { open = $bindable(), chunks, startId = null, onopen }: Props = $props();

	const snaps = $derived(chunks.filter((c) => c.relations?.length));
	let idx = $state(0);
	$effect(() => {
		if (!open) return;
		const i = startId ? snaps.findIndex((c) => c.id === startId) : -1;
		idx = i >= 0 ? i : Math.max(0, snaps.length - 1);
	});
	const cur = $derived(snaps[idx] ?? null);
	const rels = $derived<Relation[]>(cur?.relations ?? []);
	const prev = $derived<Relation[] | null>(idx > 0 ? (snaps[idx - 1].relations ?? null) : null);

	// 앞 조각들 순서를 이어받아 점 자리가 덜 흔들리게
	const order = $derived.by(() => {
		let o: string[] = [];
		for (let i = 0; i <= idx && i < snaps.length; i++) o = nodeOrder(snaps[i].relations ?? [], o);
		return o;
	});
	const SIZE = { w: 420, h: 360, r: 20 };
	const map = $derived(layout(rels, prev, order, SIZE));
	const gone = $derived(dropped(rels, prev));
	const TONES: Tone[] = ["positive", "negative", "mixed", "neutral"];
	const tone = (t: string): Tone => (TONES.includes(t as Tone) ? (t as Tone) : "neutral");
	const short = (s: string) => (s.length > 14 ? s.slice(0, 13) + "…" : s);
	const initial = (s: string) => Array.from(s)[0] ?? "?";
	let hover = $state<number | null>(null);
</script>

<Dialog bind:open title={$_("memoryStory.relationsTitle")} description={$_("memoryStory.relationsDesc")} size="xl">
	{#if !cur}
		<p class="empty">{$_("memoryStory.relationsEmpty")}</p>
	{:else}
		<div class="rmap sc-relation-map">
			<div class="step">
				<IconButton size="sm" label={$_("memoryStory.relationsPrev")} disabled={idx === 0} onclick={() => idx--}><ChevronLeft size={16} /></IconButton>
				{#if onopen && cur.msgIds[0]}
					<button type="button" class="range" onclick={() => onopen(cur.msgIds[0])}>#{cur.fromSeq}–{cur.toSeq}</button>
				{:else}
					<span class="range">#{cur.fromSeq}–{cur.toSeq}</span>
				{/if}
				<span class="count">{idx + 1} / {snaps.length}</span>
				<IconButton size="sm" label={$_("memoryStory.relationsNext")} disabled={idx >= snaps.length - 1} onclick={() => idx++}><ChevronRight size={16} /></IconButton>
				<span class="grow"></span>
				<ul class="legend" aria-label={$_("memoryStory.relationsLegend")}>
					{#each TONES as t (t)}
						<li><svg width="26" height="8" aria-hidden="true"><line class="edge t-{t}" x1="1" y1="4" x2="25" y2="4" /></svg>{$_(`memoryStory.tone.${t}`)}</li>
					{/each}
				</ul>
			</div>
			<div class="cols">
				<svg class="graph" viewBox="0 0 {SIZE.w} {SIZE.h}" role="img" aria-label={$_("memoryStory.relationsGraphAria", { values: { count: rels.length } })}>
					<defs>
						{#each TONES as t (t)}
							<marker id="rm-arrow-{t}" viewBox="0 0 10 10" refX="8" refY="5" markerWidth="7" markerHeight="7" orient="auto-start-reverse">
								<path class="head t-{t}" d="M0,1 L9,5 L0,9 z" />
							</marker>
						{/each}
					</defs>
					{#each map.edges as e, i (i)}
						<path
							class="edge t-{tone(e.rel.tone)}"
							class:fresh={e.change !== "same"}
							class:dim={hover !== null && hover !== i}
							d={e.d}
							marker-end="url(#rm-arrow-{tone(e.rel.tone)})"
						/>
					{/each}
					{#each map.edges as e, i (i)}
						<text class="label" class:dim={hover !== null && hover !== i} x={e.lx} y={e.ly} text-anchor="middle" dominant-baseline="middle">{short(e.rel.label)}</text>
					{/each}
					{#each map.nodes as n (n.name)}
						<g class="node">
							<circle cx={n.x} cy={n.y} r={SIZE.r} />
							<text class="init" x={n.x} y={n.y} text-anchor="middle" dominant-baseline="central">{initial(n.name)}</text>
							<text class="name" x={n.x} y={n.y + SIZE.r + 13} text-anchor="middle">{n.name}</text>
						</g>
					{/each}
				</svg>
				<div class="side">
					<ul class="list">
						{#each map.edges as e, i (i)}
							<li class:on={hover === i} onmouseenter={() => (hover = i)} onmouseleave={() => (hover = null)}>
								<span class="who">{e.rel.from} → {e.rel.to}</span>
								<span class="lbl">{e.rel.label}</span>
								<span class="tags">
									<span class="tone t-{tone(e.rel.tone)}">{$_(`memoryStory.tone.${tone(e.rel.tone)}`)}</span>
									{#if e.change === "new"}<Badge tone="accent">{$_("memoryStory.relationNew")}</Badge>{/if}
									{#if e.change === "changed"}<Badge>{$_("memoryStory.relationChanged")}</Badge>{/if}
								</span>
							</li>
						{/each}
					</ul>
					{#if gone.length}
						<p class="sub">{$_("memoryStory.relationsGone")}</p>
						<ul class="list gone">
							{#each gone as g (g.from + "→" + g.to)}
								<li><span class="who">{g.from} → {g.to}</span><span class="lbl">{g.label}</span></li>
							{/each}
						</ul>
					{/if}
					<p class="chunk-text">{cur.text}</p>
				</div>
			</div>
		</div>
	{/if}
</Dialog>

<style>
	.empty {
		color: var(--text-muted);
		font-size: var(--text-sm);
	}
	.rmap {
		display: flex;
		flex-direction: column;
		gap: var(--space-3);
	}
	.step {
		display: flex;
		align-items: center;
		gap: var(--space-2);
		flex-wrap: wrap;
	}
	.grow {
		flex: 1;
	}
	.range {
		font-size: var(--text-sm);
		font-variant-numeric: tabular-nums;
		background: none;
		border: none;
		padding: 0;
		color: var(--text);
		cursor: pointer;
	}
	span.range {
		cursor: default;
	}
	.count {
		font-size: var(--text-xs);
		color: var(--text-muted);
		font-variant-numeric: tabular-nums;
	}
	.legend {
		display: flex;
		gap: var(--space-3);
		list-style: none;
		margin: 0;
		padding: 0;
		font-size: var(--text-xs);
		color: var(--text-muted);
	}
	.legend li {
		display: flex;
		align-items: center;
		gap: var(--space-1);
	}
	.cols {
		display: grid;
		grid-template-columns: minmax(0, 1.2fr) minmax(0, 1fr);
		gap: var(--space-4);
		align-items: start;
	}
	@media (max-width: 720px) {
		.cols {
			grid-template-columns: 1fr;
		}
	}
	.graph {
		width: 100%;
		max-width: 520px;
		height: auto;
		background: var(--bg-sunken);
		border-radius: var(--radius-md, 8px);
	}
	.edge {
		fill: none;
		stroke-width: 1.5;
		transition: opacity 0.15s;
	}
	.edge.fresh {
		stroke-width: 2.5;
	}
	.t-positive {
		stroke: var(--success);
		fill: var(--success);
	}
	.t-negative {
		stroke: var(--danger);
		fill: var(--danger);
	}
	.t-mixed {
		stroke: var(--warning);
		fill: var(--warning);
	}
	.t-neutral {
		stroke: var(--text-muted);
		fill: var(--text-muted);
	}
	.edge.t-positive,
	.edge.t-negative,
	.edge.t-mixed,
	.edge.t-neutral {
		fill: none;
	}
	/* 결은 색만이 아니라 선 모양으로도: 좋음 실선, 나쁨 긴 점선, 엇갈림 점·선, 중립 점선 */
	.edge.t-negative {
		stroke-dasharray: 7 4;
	}
	.edge.t-mixed {
		stroke-dasharray: 8 3 2 3;
	}
	.edge.t-neutral {
		stroke-dasharray: 2 3;
	}
	.head {
		stroke: none;
	}
	.label {
		font-size: 11px;
		fill: var(--text);
		paint-order: stroke;
		stroke: var(--bg-sunken);
		stroke-width: 4px;
		stroke-linejoin: round;
		transition: opacity 0.15s;
	}
	.dim {
		opacity: 0.2;
	}
	.node circle {
		fill: var(--surface);
		stroke: var(--accent);
		stroke-width: 2;
	}
	.node .init {
		font-size: 14px;
		font-weight: 600;
		fill: var(--text);
	}
	.node .name {
		font-size: 12px;
		fill: var(--text);
		paint-order: stroke;
		stroke: var(--bg-sunken);
		stroke-width: 4px;
	}
	.side {
		display: flex;
		flex-direction: column;
		gap: var(--space-2);
		min-width: 0;
	}
	.list {
		list-style: none;
		margin: 0;
		padding: 0;
		display: flex;
		flex-direction: column;
		gap: var(--space-1);
	}
	.list li {
		display: grid;
		grid-template-columns: auto 1fr;
		gap: 2px var(--space-2);
		padding: var(--space-1) var(--space-2);
		border-radius: var(--radius-sm, 6px);
		font-size: var(--text-sm);
	}
	.list li.on {
		background: var(--surface-hover);
	}
	.who {
		font-weight: 600;
		white-space: nowrap;
	}
	.lbl {
		overflow-wrap: anywhere;
	}
	.tags {
		grid-column: 1 / -1;
		display: flex;
		gap: var(--space-1);
		align-items: center;
	}
	.tone {
		font-size: var(--text-xs);
		color: var(--text-muted);
	}
	.tone::before {
		content: "";
		display: inline-block;
		width: 8px;
		height: 8px;
		border-radius: 50%;
		margin-right: 4px;
		background: currentColor;
	}
	.tone.t-positive {
		color: var(--success);
	}
	.tone.t-negative {
		color: var(--danger);
	}
	.tone.t-mixed {
		color: var(--warning);
	}
	.gone li {
		color: var(--text-faint);
		text-decoration: line-through;
	}
	.sub {
		margin: var(--space-2) 0 0;
		font-size: var(--text-xs);
		color: var(--text-muted);
	}
	.chunk-text {
		margin: var(--space-2) 0 0;
		padding-top: var(--space-2);
		border-top: 1px solid var(--border);
		font-size: var(--text-xs);
		color: var(--text-muted);
		white-space: pre-wrap;
		overflow-wrap: anywhere;
	}
</style>
