<script lang="ts">
	// 변수 흐름 통계 (M58): 이야기가 지나며 AI가 바꾼 변수(meta.varChanges)가 어떻게 흘렀는지.
	// 위: 메시지마다 바뀐 변수 수(어디서 많이 움직였나), 왼쪽: 변수 목록(바뀐 횟수·지금 값·작은 추세선),
	// 오른쪽: 고른 변수 — 숫자면 계단 선 그래프, 아니면 값이 바뀐 차례. 아래 표의 줄을 누르면 그 메시지로.
	import { _ } from "svelte-i18n";
	import { Dialog } from "$shared/ui";
	import { changeActivity, varFlows, type FlowPoint, type VarFlow } from "./flow";

	interface Props {
		open: boolean;
		messages: readonly { id?: string; meta?: unknown }[];
		onjump?: (messageId: string) => void;
	}
	let { open = $bindable(), messages, onjump }: Props = $props();

	const flows = $derived(open ? varFlows(messages) : []);
	const activity = $derived(open ? changeActivity(messages) : []);
	const maxActivity = $derived(Math.max(1, ...activity));
	let pickedKey = $state<string | null>(null);
	const picked = $derived(flows.find((f) => f.key === pickedKey) ?? flows[0] ?? null);
	const total = $derived(messages.length);

	// ---- 그래프 좌표 ----
	const W = 520;
	const H = 200;
	const PAD = { l: 40, r: 12, t: 12, b: 24 };
	const x = (no: number) => PAD.l + ((no - 1) / Math.max(1, total - 1)) * (W - PAD.l - PAD.r);
	function yScale(f: VarFlow) {
		const lo = f.min ?? 0;
		const hi = f.max ?? 1;
		const span = hi - lo || 1;
		return (v: number) => PAD.t + (1 - (v - lo) / span) * (H - PAD.t - PAD.b);
	}
	/** 계단 선: 값은 다음 바뀜까지 그대로 (시작 값은 1번 메시지부터) */
	function stepPath(f: VarFlow): string {
		const y = yScale(f);
		const startNum = f.start === null ? null : Number(f.start);
		const pts = f.points;
		let d = startNum !== null ? `M${x(1)},${y(startNum)} H${x(pts[0].no)} V${y(pts[0].num as number)}` : `M${x(pts[0].no)},${y(pts[0].num as number)}`;
		for (let i = 1; i < pts.length; i++) d += ` H${x(pts[i].no)} V${y(pts[i].num as number)}`;
		return d + ` H${x(total)}`;
	}
	/** 목록의 작은 추세선 */
	function spark(f: VarFlow): string {
		if (!f.numeric || f.min === null || f.max === null) return "";
		const lo = f.min;
		const span = f.max - lo || 1;
		const sx = (no: number) => 2 + ((no - 1) / Math.max(1, total - 1)) * 56;
		const sy = (v: number) => 2 + (1 - (v - lo) / span) * 16;
		const pts = [...(f.start !== null ? [{ no: 1, v: Number(f.start) }] : []), ...f.points.map((p) => ({ no: p.no, v: p.num as number }))];
		return pts.map((p, i) => `${i ? "L" : "M"}${sx(p.no)},${sy(p.v)}`).join(" ") + ` L${sx(total)},${sy(pts[pts.length - 1].v)}`;
	}
	const ticks = (f: VarFlow) => (f.min === null || f.max === null ? [] : f.min === f.max ? [f.min] : [f.max, (f.min + f.max) / 2, f.min]);
	const fmt = (n: number) => (Number.isInteger(n) ? String(n) : n.toFixed(1));

	let hover = $state<FlowPoint | null>(null);
	function jump(p: FlowPoint) {
		if (!p.messageId || !onjump) return;
		onjump(p.messageId);
		open = false;
	}
</script>

<Dialog bind:open title={$_("varFlow.title")} description={$_("varFlow.desc")} size="xl">
	{#if !flows.length}
		<p class="empty">{$_("varFlow.empty")}</p>
	{:else}
		<div class="flow sc-var-flow">
			<section class="activity" aria-label={$_("varFlow.activityAria")}>
				<h4>{$_("varFlow.activity")}</h4>
				<div class="bars">
					{#each activity as n, i (i)}
						<span class="bar" class:on={!!picked?.points.some((p) => p.no === i + 1)} style:height="{n ? Math.max(12, (n / maxActivity) * 100) : 0}%" title={$_("varFlow.activityTitle", { values: { no: i + 1, count: n } })}></span>
					{/each}
				</div>
				<div class="axis"><span>#1</span><span>#{total}</span></div>
			</section>
			<div class="cols">
				<ul class="vars" role="listbox" aria-label={$_("varFlow.varsAria")}>
					{#each flows as f (f.key)}
						<li>
							<button role="option" aria-selected={picked?.key === f.key} class:on={picked?.key === f.key} onclick={() => (pickedKey = f.key)}>
								<span class="k">{f.key}</span>
								<span class="meta">{$_("varFlow.changes", { values: { count: f.points.length } })} · {f.last}</span>
								{#if f.numeric}<svg class="spark" viewBox="0 0 60 20" aria-hidden="true"><path d={spark(f)} /></svg>{/if}
							</button>
						</li>
					{/each}
				</ul>
				{#if picked}
					{@const f = picked}
					<section class="detail">
						<div class="stats">
							<div><small>{$_("varFlow.statStart")}</small><b>{f.start ?? "—"}</b></div>
							<div><small>{$_("varFlow.statNow")}</small><b>{f.last}</b></div>
							<div><small>{$_("varFlow.statChanges")}</small><b>{f.points.length}</b></div>
							{#if f.numeric}
								<div><small>{$_("varFlow.statRange")}</small><b>{fmt(f.min ?? 0)} ~ {fmt(f.max ?? 0)}</b></div>
								<div><small>{$_("varFlow.statDelta")}</small><b class:up={(f.delta ?? 0) > 0} class:down={(f.delta ?? 0) < 0}>{(f.delta ?? 0) > 0 ? "+" : ""}{fmt(f.delta ?? 0)}</b></div>
							{/if}
						</div>
						{#if f.numeric}
							{@const y = yScale(f)}
							<div class="chart">
								<svg viewBox="0 0 {W} {H}" role="img" aria-label={$_("varFlow.chartAria", { values: { key: f.key } })}>
									{#each ticks(f) as t (t)}
										<line class="grid" x1={PAD.l} x2={W - PAD.r} y1={y(t)} y2={y(t)} />
										<text class="tick" x={PAD.l - 6} y={y(t) + 4} text-anchor="end">{fmt(t)}</text>
									{/each}
									<text class="tick" x={PAD.l} y={H - 6}>#1</text>
									<text class="tick" x={W - PAD.r} y={H - 6} text-anchor="end">#{total}</text>
									<path class="line" d={stepPath(f)} />
									{#each f.points as p (p.no)}
										<!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
										<g class="pt" onmouseenter={() => (hover = p)} onmouseleave={() => (hover = null)} onclick={() => jump(p)}>
											<circle class="hit" cx={x(p.no)} cy={y(p.num as number)} r="12" />
											<circle class="dot" cx={x(p.no)} cy={y(p.num as number)} r="4" />
										</g>
									{/each}
								</svg>
								{#if hover}
									<div class="tip" style:left="{(x(hover.no) / W) * 100}%" style:top="{(y(hover.num as number) / H) * 100}%">
										<b>#{hover.no}</b> {hover.from ?? "—"} → {hover.to}
									</div>
								{/if}
							</div>
						{/if}
						<table>
							<thead><tr><th>{$_("varFlow.colMsg")}</th><th>{$_("varFlow.colFrom")}</th><th>{$_("varFlow.colTo")}</th></tr></thead>
							<tbody>
								{#each f.points as p (p.no)}
									<tr class:hl={hover?.no === p.no}>
										<td>{#if onjump && p.messageId}<button class="link" onclick={() => jump(p)}>#{p.no}</button>{:else}#{p.no}{/if}</td>
										<td class="v">{p.from ?? "—"}</td>
										<td class="v">{p.to}</td>
									</tr>
								{/each}
							</tbody>
						</table>
					</section>
				{/if}
			</div>
			<p class="note">{$_("varFlow.note")}</p>
		</div>
	{/if}
</Dialog>

<style>
	.empty {
		margin: 0;
		padding: var(--space-6) 0;
		text-align: center;
		color: var(--text-faint);
	}
	.flow {
		display: flex;
		flex-direction: column;
		gap: var(--space-4);
	}
	h4 {
		margin: 0 0 var(--space-2);
		font-size: var(--text-sm);
		color: var(--text-muted);
	}
	.bars {
		display: flex;
		align-items: flex-end;
		gap: 1px;
		height: 44px;
		padding-bottom: 1px;
		border-bottom: 1px solid var(--border);
	}
	.bar {
		flex: 1;
		min-width: 1px;
		max-width: 14px;
		border-radius: 2px 2px 0 0;
		background: color-mix(in oklab, var(--text-faint) 55%, transparent);
	}
	.bar.on {
		background: var(--accent);
	}
	.axis {
		display: flex;
		justify-content: space-between;
		margin-top: 2px;
		font-size: var(--text-xs);
		color: var(--text-faint);
	}
	.cols {
		display: grid;
		grid-template-columns: minmax(160px, 220px) minmax(0, 1fr);
		gap: var(--space-4);
		min-height: 0;
	}
	@media (max-width: 640px) {
		.cols {
			grid-template-columns: minmax(0, 1fr);
		}
	}
	.vars {
		display: flex;
		flex-direction: column;
		gap: 2px;
		max-height: 420px;
		overflow: auto;
		margin: 0;
		padding: 0;
		list-style: none;
	}
	.vars button {
		display: grid;
		grid-template-columns: minmax(0, 1fr) auto;
		gap: 0 var(--space-2);
		width: 100%;
		padding: var(--space-2);
		border: none;
		border-radius: var(--radius-sm);
		background: transparent;
		color: inherit;
		font: inherit;
		text-align: left;
		cursor: pointer;
	}
	.vars button:hover {
		background: var(--surface-hover);
	}
	.vars button.on {
		background: color-mix(in oklab, var(--accent) 14%, transparent);
	}
	.k {
		font-weight: 600;
		font-size: var(--text-sm);
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
	}
	.meta {
		grid-column: 1;
		font-size: var(--text-xs);
		color: var(--text-muted);
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
	}
	.spark {
		grid-column: 2;
		grid-row: 1 / span 2;
		align-self: center;
		width: 60px;
		height: 20px;
	}
	.spark path {
		fill: none;
		stroke: var(--accent);
		stroke-width: 1.5;
		stroke-linejoin: round;
	}
	.detail {
		display: flex;
		flex-direction: column;
		gap: var(--space-3);
		min-width: 0;
	}
	.stats {
		display: flex;
		flex-wrap: wrap;
		gap: var(--space-2);
	}
	.stats div {
		display: flex;
		flex-direction: column;
		gap: 2px;
		min-width: 80px;
		padding: var(--space-2) var(--space-3);
		border-radius: var(--radius-sm);
		background: var(--bg-sunken);
	}
	.stats small {
		font-size: var(--text-xs);
		color: var(--text-muted);
	}
	.stats b {
		font-size: var(--text-md, 15px);
		overflow-wrap: anywhere;
	}
	.chart {
		position: relative;
		max-width: 560px;
	}
	.chart svg {
		display: block;
		width: 100%;
		height: auto;
		overflow: visible;
	}
	.grid {
		stroke: var(--border);
		stroke-width: 1;
	}
	.tick {
		fill: var(--text-faint);
		font-size: 11px;
	}
	.line {
		fill: none;
		stroke: var(--accent);
		stroke-width: 2;
		stroke-linejoin: round;
	}
	.pt {
		cursor: pointer;
	}
	.hit {
		fill: transparent;
	}
	.dot {
		fill: var(--accent);
		stroke: var(--surface);
		stroke-width: 2;
	}
	.pt:hover .dot {
		r: 6;
	}
	.tip {
		position: absolute;
		transform: translate(-50%, calc(-100% - 12px));
		padding: 4px 8px;
		border: 1px solid var(--border);
		border-radius: var(--radius-sm);
		background: var(--surface);
		box-shadow: var(--shadow-md);
		font-size: var(--text-xs);
		white-space: nowrap;
		pointer-events: none;
	}
	table {
		width: 100%;
		border-collapse: collapse;
		font-size: var(--text-sm);
	}
	th {
		padding: var(--space-1) var(--space-2);
		border-bottom: 1px solid var(--border);
		color: var(--text-muted);
		font-weight: 500;
		font-size: var(--text-xs);
		text-align: left;
	}
	td {
		padding: var(--space-1) var(--space-2);
		border-bottom: 1px solid color-mix(in oklab, var(--border) 50%, transparent);
	}
	td.v {
		overflow-wrap: anywhere;
	}
	tr.hl td {
		background: color-mix(in oklab, var(--accent) 10%, transparent);
	}
	.link {
		padding: 0;
		border: none;
		background: none;
		color: var(--accent);
		font: inherit;
		cursor: pointer;
	}
	.note {
		margin: 0;
		font-size: var(--text-xs);
		color: var(--text-faint);
	}
</style>
