<script lang="ts">
	// 인물 관계도 보드 (M93): 드라마 인물 관계도처럼 가운데 주인공, 둘레에 인물, 화살표마다 "어떻게 생각하는지" 한 줄.
	// 요약 조각마다 받은 관계도 스냅샷을 위쪽 단계 버튼으로 넘겨 보고, 옆 목록에서 사람마다 상대를 어떻게 여기는지 한 줄씩 본다.
	// 인물을 누르면 그 사람과 이어진 관계만 밝게. 결은 색과 선 모양 둘 다로 (좋음 실선, 나쁨 긴 점선, 엇갈림 점·선, 중립 점선)
	// 프사는 출연진 그림이 먼저 (M94). 휠·두 손가락으로 확대, 끌어서 옮기기, 모서리 버튼으로 확대·축소·맞춤
	import { onMount } from "svelte";
	import { _ } from "svelte-i18n";
	import { ChevronLeft, ChevronRight, Maximize, Minus, Plus, X } from "@lucide/svelte";
	import type { AvatarFit, Relation, SummaryChunk_Serialize } from "$ipc/bindings";
	import { Avatar, Badge, IconButton } from "$shared/ui";
	import { fileSrc } from "$shared/ipc/file";
	import { library, type Conversation } from "$features/character/library.svelte";
	import { castStore } from "$features/character/castStore.svelte";
	import { castFit } from "$features/cast/cast.svelte";
	import { boardLayout, byPerson, centerName, dropped, nodeOrder, type Tone } from "./relationMap";

	interface Props {
		conv: Conversation;
		/** 관계도가 있는 조각들 (차례대로) */
		chunks: readonly SummaryChunk_Serialize[];
		/** 처음 보여줄 조각 id (없으면 마지막) */
		startId?: string | null;
		onopen?: (messageId: string) => void;
		onclose: () => void;
	}
	let { conv, chunks, startId = null, onopen, onclose }: Props = $props();

	const snaps = $derived(chunks.filter((c) => c.relations?.length));
	let idx = $state(0);
	onMount(() => {
		const i = startId ? snaps.findIndex((c) => c.id === startId) : -1;
		idx = i >= 0 ? i : Math.max(0, snaps.length - 1);
	});
	const cur = $derived(snaps[idx] ?? null);
	const rels = $derived<Relation[]>(cur?.relations ?? []);
	const prev = $derived<Relation[] | null>(idx > 0 ? (snaps[idx - 1].relations ?? null) : null);
	// 앞 조각들 순서를 이어받아 자리가 덜 흔들리게
	const order = $derived.by(() => {
		let o: string[] = [];
		for (let i = 0; i <= idx && i < snaps.length; i++) o = nodeOrder(snaps[i].relations ?? [], o);
		return o.filter((n) => rels.some((r) => r.from === n || r.to === n));
	});
	const SIZE = { w: 1000, h: 720, r: 42 };
	const LABEL = { w: 176, h: 56 };
	const center = $derived(centerName(rels, order));
	const map = $derived(boardLayout(rels, prev, order, SIZE, center));
	const people = $derived(byPerson(rels, order));
	const gone = $derived(dropped(rels, prev));
	const TONES: Tone[] = ["positive", "negative", "mixed", "neutral"];
	const tone = (t: string): Tone => (TONES.includes(t as Tone) ? (t as Tone) : "neutral");

	/** 누른 인물 (그 사람과 이어진 관계만 밝게) */
	let focus = $state<string | null>(null);
	const lit = (r: Relation) => !focus || r.from === focus || r.to === focus;
	function toggleFocus(name: string) {
		focus = focus === name ? null : name;
	}

	// 이름으로 그림 찾기: 이 대화의 출연진(이름·다른 이름) → 대화 캐릭터·페르소나 → 같은 이름의 캐릭터
	onMount(() => castStore.ensure(conv.id));
	const cast = $derived(castStore.byConv[conv.id] ?? []);
	const convChar = $derived(library.character(conv.characterId));
	const convPersona = $derived(library.persona(library.convPersonaId(conv)));
	const same = (a: string, b: string) => a.trim().toLowerCase() === b.trim().toLowerCase();
	function avatarOf(name: string): { src: string | null; color: string | null; fit: AvatarFit | null } {
		const m = cast.find((x) => x.avatar && (same(x.name, name) || x.aliases.some((a) => same(a, name))));
		if (m) return { src: fileSrc(m.avatar), color: m.color || null, fit: castFit(m.avatarFit) };
		const c = convChar?.name === name ? convChar : convPersona?.name === name ? convPersona : library.characterByName(name);
		return { src: fileSrc(c?.avatar ?? null), color: c?.color || null, fit: c?.avatarFit ?? null };
	}

	// ---- 확대·옮기기 (M94): 그림 좌표(viewBox) 위의 이동 tx·ty와 배율 k ----
	const MIN_K = 0.5;
	const MAX_K = 4;
	let k = $state(1);
	let tx = $state(0);
	let ty = $state(0);
	let svgEl = $state<SVGSVGElement | null>(null);
	/** 화면 좌표 → 그림 좌표 */
	function toBoard(clientX: number, clientY: number): { x: number; y: number } {
		const m = svgEl?.getScreenCTM();
		if (!m) return { x: SIZE.w / 2, y: SIZE.h / 2 };
		const p = new DOMPoint(clientX, clientY).matrixTransform(m.inverse());
		return { x: p.x, y: p.y };
	}
	/** 그림 좌표 p를 제자리에 둔 채 배율을 바꿈 */
	function zoomAt(p: { x: number; y: number }, next: number) {
		const k2 = Math.min(MAX_K, Math.max(MIN_K, next));
		tx = p.x - (p.x - tx) * (k2 / k);
		ty = p.y - (p.y - ty) * (k2 / k);
		k = k2;
	}
	const zoomBy = (f: number) => zoomAt({ x: SIZE.w / 2, y: SIZE.h / 2 }, k * f);
	function resetView() {
		k = 1;
		tx = 0;
		ty = 0;
	}
	function onWheel(e: WheelEvent) {
		e.preventDefault();
		zoomAt(toBoard(e.clientX, e.clientY), k * Math.exp(-e.deltaY * 0.0015));
	}
	// 끌기·두 손가락 확대. 손가락이 조금이라도 움직였으면 인물 누르기로 치지 않음
	const pointers = new Map<number, { x: number; y: number }>();
	let pinch: { dist: number; k: number } | null = null;
	let dragged = false;
	function onPointerDown(e: PointerEvent) {
		if (e.button !== 0) return;
		pointers.set(e.pointerId, { x: e.clientX, y: e.clientY });
		if (pointers.size === 1) dragged = false;
		if (pointers.size === 2) {
			const [a, b] = [...pointers.values()];
			pinch = { dist: Math.hypot(a.x - b.x, a.y - b.y) || 1, k };
		}
		window.addEventListener("pointermove", onPointerMove);
		window.addEventListener("pointerup", onPointerUp);
		window.addEventListener("pointercancel", onPointerUp);
	}
	function onPointerMove(e: PointerEvent) {
		const last = pointers.get(e.pointerId);
		if (!last) return;
		const now = { x: e.clientX, y: e.clientY };
		pointers.set(e.pointerId, now);
		if (pointers.size >= 2 && pinch) {
			const [a, b] = [...pointers.values()];
			const mid = toBoard((a.x + b.x) / 2, (a.y + b.y) / 2);
			zoomAt(mid, pinch.k * (Math.hypot(a.x - b.x, a.y - b.y) / pinch.dist));
			dragged = true;
			return;
		}
		const p0 = toBoard(last.x, last.y);
		const p1 = toBoard(now.x, now.y);
		if (Math.hypot(now.x - last.x, now.y - last.y) > 0) {
			tx += p1.x - p0.x;
			ty += p1.y - p0.y;
		}
		if (Math.hypot(e.movementX, e.movementY) > 0) dragged = dragged || pointers.size === 1;
	}
	function onPointerUp(e: PointerEvent) {
		pointers.delete(e.pointerId);
		if (pointers.size < 2) pinch = null;
		if (pointers.size === 0) {
			window.removeEventListener("pointermove", onPointerMove);
			window.removeEventListener("pointerup", onPointerUp);
			window.removeEventListener("pointercancel", onPointerUp);
		}
	}
	onMount(() => () => {
		window.removeEventListener("pointermove", onPointerMove);
		window.removeEventListener("pointerup", onPointerUp);
		window.removeEventListener("pointercancel", onPointerUp);
	});
	function clickNode(name: string) {
		if (dragged) return;
		toggleFocus(name);
	}

	let dialogEl = $state<HTMLDivElement | null>(null);
	onMount(() => {
		const prevFocus = document.activeElement instanceof HTMLElement ? document.activeElement : null;
		dialogEl?.querySelector<HTMLElement>("button")?.focus();
		return () => prevFocus?.focus();
	});
	function onKeydown(e: KeyboardEvent) {
		if (e.key === "Escape") {
			if (focus) focus = null;
			else onclose();
		} else if (e.key === "ArrowLeft" && idx > 0) idx--;
		else if (e.key === "ArrowRight" && idx < snaps.length - 1) idx++;
		else if (e.key === "+" || e.key === "=") zoomBy(1.25);
		else if (e.key === "-") zoomBy(0.8);
		else if (e.key === "0") resetView();
	}
	function portal(node: HTMLElement) {
		document.body.appendChild(node);
		return { destroy: () => node.remove() };
	}
</script>

<svelte:window onkeydown={onKeydown} />

<div use:portal bind:this={dialogEl} class="rb-backdrop sc-relation-board" role="dialog" aria-modal="true" aria-label={$_("memoryStory.relationsTitle")}>
	<header class="rb-bar" data-tauri-drag-region>
		<div class="bar-left" data-tauri-drag-region>
			<h3 data-tauri-drag-region>{$_("memoryStory.relationsTitle")}</h3>
			<span class="hint" data-tauri-drag-region>{$_("memoryStory.relationsBoardHint")}</span>
		</div>
		<IconButton size="sm" label={$_("memoryStory.relationsClose")} onclick={onclose}><X /></IconButton>
	</header>

	{#if !cur}
		<p class="empty">{$_("memoryStory.relationsEmpty")}</p>
	{:else}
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

		<div class="rb-body">
			<div class="canvas">
				<div class="zoom-bar" role="group" aria-label={$_("memoryStory.relationsZoomAria")}>
					<IconButton size="sm" label={$_("memoryStory.relationsZoomIn")} disabled={k >= MAX_K} onclick={() => zoomBy(1.25)}><Plus size={16} /></IconButton>
					<span class="zoom-pct">{Math.round(k * 100)}%</span>
					<IconButton size="sm" label={$_("memoryStory.relationsZoomOut")} disabled={k <= MIN_K} onclick={() => zoomBy(0.8)}><Minus size={16} /></IconButton>
					<IconButton size="sm" label={$_("memoryStory.relationsZoomReset")} onclick={resetView}><Maximize size={16} /></IconButton>
				</div>
				<!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
				<svg
					bind:this={svgEl}
					class="graph"
					viewBox="0 0 {SIZE.w} {SIZE.h}"
					role="img"
					aria-label={$_("memoryStory.relationsGraphAria", { values: { count: rels.length } })}
					onwheel={onWheel}
					onpointerdown={onPointerDown}
				>
					<defs>
						{#each TONES as t (t)}
							<marker id="rb-arrow-{t}" viewBox="0 0 10 10" refX="8" refY="5" markerWidth="8" markerHeight="8" orient="auto-start-reverse">
								<path class="head t-{t}" d="M0,1 L9,5 L0,9 z" />
							</marker>
						{/each}
					</defs>
					<g transform="translate({tx} {ty}) scale({k})">
					{#each map.edges as e, i (i)}
						<path class="edge t-{tone(e.rel.tone)}" class:fresh={e.change !== "same"} class:dim={!lit(e.rel)} d={e.d} marker-end="url(#rb-arrow-{tone(e.rel.tone)})" />
					{/each}
					{#each map.nodes as n (n.name)}
						{@const av = avatarOf(n.name)}
						<g
							class="node"
							class:center={n.name === center}
							class:dim={!!focus && focus !== n.name && !rels.some((r) => (r.from === focus && r.to === n.name) || (r.to === focus && r.from === n.name))}
							class:on={focus === n.name}
							role="button"
							tabindex="0"
							aria-pressed={focus === n.name}
							aria-label={n.name}
							onclick={() => clickNode(n.name)}
							onkeydown={(ev) => (ev.key === "Enter" || ev.key === " ") && (ev.preventDefault(), toggleFocus(n.name))}
						>
							<circle class="ring" cx={n.x} cy={n.y} r={SIZE.r + 4} />
							<foreignObject x={n.x - SIZE.r} y={n.y - SIZE.r} width={SIZE.r * 2} height={SIZE.r * 2}>
								<div class="node-av"><Avatar name={n.name} src={av.src} color={av.color} fit={av.fit} size={SIZE.r * 2} /></div>
							</foreignObject>
							<text class="name" x={n.x} y={n.y + SIZE.r + 22} text-anchor="middle">{n.name}</text>
						</g>
					{/each}
					{#each map.edges as e, i (i)}
						<foreignObject x={e.lx - LABEL.w / 2} y={e.ly - LABEL.h / 2} width={LABEL.w} height={LABEL.h} class:dim={!lit(e.rel)}>
							<div class="pill-wrap">
								<span class="pill t-{tone(e.rel.tone)}" class:fresh={e.change !== "same"} title="{e.rel.from} → {e.rel.to}: {e.rel.label}">{e.rel.label}</span>
							</div>
						</foreignObject>
					{/each}
					</g>
				</svg>
			</div>

			<aside class="side">
				<ul class="people">
					{#each people as p (p.name)}
						{@const av = avatarOf(p.name)}
						<li class:on={focus === p.name} class:dim={!!focus && focus !== p.name}>
							<button type="button" class="who" aria-pressed={focus === p.name} onclick={() => toggleFocus(p.name)}>
								<Avatar name={p.name} src={av.src} color={av.color} fit={av.fit} size={26} />
								<span class="pname">{p.name}</span>
							</button>
							<ul class="lines">
								{#each p.sees as r (r.to)}
									<li>
										<span class="tone-dot t-{tone(r.tone)}" aria-label={$_(`memoryStory.tone.${tone(r.tone)}`)}></span>
										<span class="to">→ {r.to}</span>
										<span class="said">{r.label}</span>
										{#if prev}
											{@const ch = prev.find((x) => x.from === r.from && x.to === r.to)}
											{#if !ch}<Badge tone="accent">{$_("memoryStory.relationNew")}</Badge>{:else if ch.label !== r.label || ch.tone !== r.tone}<Badge>{$_("memoryStory.relationChanged")}</Badge>{/if}
										{/if}
									</li>
								{/each}
								{#if focus === p.name}
									{#each p.seenBy as r (r.from)}
										<li class="in">
											<span class="tone-dot t-{tone(r.tone)}" aria-label={$_(`memoryStory.tone.${tone(r.tone)}`)}></span>
											<span class="to">← {r.from}</span>
											<span class="said">{r.label}</span>
										</li>
									{/each}
								{/if}
							</ul>
						</li>
					{/each}
				</ul>
				{#if gone.length}
					<p class="sub">{$_("memoryStory.relationsGone")}</p>
					<ul class="lines gone">
						{#each gone as g (g.from + "→" + g.to)}
							<li><span class="to">{g.from} → {g.to}</span><span class="said">{g.label}</span></li>
						{/each}
					</ul>
				{/if}
				<p class="chunk-text">{cur.text}</p>
			</aside>
		</div>
	{/if}
</div>

<style>
	.rb-backdrop {
		position: fixed;
		inset: 0;
		z-index: var(--z-viewer);
		display: flex;
		flex-direction: column;
		background: var(--bg);
		color: var(--text);
	}
	.rb-bar {
		display: flex;
		align-items: center;
		justify-content: space-between;
		gap: var(--space-3);
		padding: var(--space-2) var(--space-4);
		border-bottom: 1px solid var(--border);
		background: var(--surface);
		flex-shrink: 0;
	}
	.bar-left {
		display: flex;
		align-items: baseline;
		gap: var(--space-3);
		min-width: 0;
	}
	.bar-left h3 {
		margin: 0;
		font-size: var(--text-md);
		white-space: nowrap;
	}
	.hint {
		font-size: var(--text-xs);
		color: var(--text-muted);
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
	}
	.empty {
		padding: var(--space-4);
		color: var(--text-muted);
	}
	.step {
		display: flex;
		align-items: center;
		gap: var(--space-2);
		flex-wrap: wrap;
		padding: var(--space-2) var(--space-4);
		flex-shrink: 0;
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
	.rb-body {
		flex: 1;
		min-height: 0;
		display: grid;
		grid-template-columns: minmax(0, 1fr) minmax(16rem, 22rem);
		gap: var(--space-3);
		padding: 0 var(--space-4) var(--space-4);
	}
	@media (max-width: 820px) {
		.rb-body {
			grid-template-columns: 1fr;
			grid-template-rows: auto auto;
			overflow-y: auto;
		}
	}
	.canvas {
		min-height: 0;
		display: flex;
		align-items: center;
		justify-content: center;
		background: var(--bg-sunken);
		border-radius: var(--radius-md);
		overflow: hidden;
		position: relative;
	}
	.zoom-bar {
		position: absolute;
		top: var(--space-2);
		right: var(--space-2);
		z-index: 1;
		display: flex;
		align-items: center;
		gap: 2px;
		padding: 2px;
		border: 1px solid var(--border);
		border-radius: var(--radius-md);
		background: var(--surface);
	}
	.zoom-pct {
		min-width: 3.2em;
		text-align: center;
		font-size: var(--text-xs);
		color: var(--text-muted);
		font-variant-numeric: tabular-nums;
	}
	.graph {
		width: 100%;
		height: 100%;
		max-height: 100%;
		cursor: grab;
		touch-action: none;
		user-select: none;
	}
	.graph:active {
		cursor: grabbing;
	}
	.edge {
		fill: none;
		stroke-width: 2;
		transition: opacity 0.15s;
	}
	.edge.fresh {
		stroke-width: 3.5;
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
	.edge.t-negative {
		stroke-dasharray: 9 5;
	}
	.edge.t-mixed {
		stroke-dasharray: 10 4 2 4;
	}
	.edge.t-neutral {
		stroke-dasharray: 2 4;
	}
	.head {
		stroke: none;
	}
	.dim {
		opacity: 0.15;
	}
	.node {
		cursor: pointer;
		transition: opacity 0.15s;
		outline: none;
	}
	.node .ring {
		fill: var(--surface);
		stroke: var(--border-strong);
		stroke-width: 2;
	}
	.node.center .ring {
		stroke: var(--accent);
		stroke-width: 4;
	}
	.node.on .ring,
	.node:focus-visible .ring {
		stroke: var(--accent);
		stroke-width: 5;
	}
	.node foreignObject {
		pointer-events: none;
	}
	.node-av {
		width: 100%;
		height: 100%;
		display: flex;
	}
	.node .name {
		font-size: 19px;
		font-weight: 700;
		fill: var(--text);
		paint-order: stroke;
		stroke: var(--bg-sunken);
		stroke-width: 5px;
		stroke-linejoin: round;
	}
	foreignObject {
		overflow: visible;
		transition: opacity 0.15s;
		pointer-events: none;
	}
	.pill-wrap {
		width: 100%;
		height: 100%;
		display: flex;
		align-items: center;
		justify-content: center;
	}
	.pill {
		pointer-events: auto;
		max-width: 100%;
		padding: 3px 9px;
		border-radius: 999px;
		border: 2px solid currentColor;
		background: var(--surface);
		color: var(--text-muted);
		font-size: 14px;
		line-height: 1.3;
		text-align: center;
		display: -webkit-box;
		-webkit-line-clamp: 2;
		line-clamp: 2;
		-webkit-box-orient: vertical;
		overflow: hidden;
		overflow-wrap: anywhere;
	}
	.pill.t-positive {
		color: var(--success);
	}
	.pill.t-negative {
		color: var(--danger);
	}
	.pill.t-mixed {
		color: var(--warning);
	}
	.pill.fresh {
		font-weight: 700;
	}
	.side {
		min-height: 0;
		overflow-y: auto;
		display: flex;
		flex-direction: column;
		gap: var(--space-2);
	}
	.people,
	.lines {
		list-style: none;
		margin: 0;
		padding: 0;
	}
	.people {
		display: flex;
		flex-direction: column;
		gap: var(--space-2);
	}
	.people > li {
		padding: var(--space-2);
		border: 1px solid var(--border);
		border-radius: var(--radius-md);
		background: var(--surface);
		transition: opacity 0.15s;
	}
	.people > li.on {
		border-color: var(--accent);
	}
	.who {
		display: flex;
		align-items: center;
		gap: var(--space-2);
		background: none;
		border: none;
		padding: 0;
		color: var(--text);
		cursor: pointer;
		font: inherit;
	}
	.pname {
		font-weight: 700;
	}
	.lines {
		display: flex;
		flex-direction: column;
		gap: 2px;
		margin-top: var(--space-1);
	}
	.lines li {
		display: flex;
		align-items: baseline;
		flex-wrap: wrap;
		gap: 2px var(--space-2);
		font-size: var(--text-sm);
	}
	.lines li.in {
		color: var(--text-muted);
	}
	.tone-dot {
		width: 8px;
		height: 8px;
		border-radius: 50%;
		flex-shrink: 0;
		align-self: center;
		background: var(--text-muted);
	}
	.tone-dot.t-positive {
		background: var(--success);
	}
	.tone-dot.t-negative {
		background: var(--danger);
	}
	.tone-dot.t-mixed {
		background: var(--warning);
	}
	.to {
		font-weight: 600;
		white-space: nowrap;
	}
	.said {
		overflow-wrap: anywhere;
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
