<script lang="ts">
	import { untrack } from "svelte";
	import { t } from "$/i18n/index.svelte";
	import IconButton from "$/ui/IconButton.svelte";
	import type { Memory } from "./memories";
	import { EDGES, facing, limit, middleOf, placesOf, project, START, ZOOM, type Eye } from "./space";

	/** Memories as points. Dragging turns them, a wheel or two fingers bring them closer, and a press picks one. */
	interface Props {
		memories: Memory[];
		/** Those the next reply is told. */
		used: Set<string>;
		selected: string | null;
		/** What a search found. The others fade. */
		shown: Set<string> | null;
		onpick: (id: string | null) => void;
	}
	let { memories, used, selected, shown, onpick }: Props = $props();
	/** This far from a point still presses it. */
	const REACH = { mouse: 14, touch: 24 };
	/** Moved further than this, it was a drag. */
	const SLIP = 5;
	const LETTERS = 16;
	const TURN = Math.PI / 12;
	const PER_PIXEL = 0.008;
	let width = $state(0);
	let height = $state(0);
	let hovered = $state<string | null>(null);
	let holding = $state(false);
	let eye = $state.raw<Eye>(START);
	let frame = 0;

	function look(next: Eye, glide = true) {
		cancelAnimationFrame(frame);
		const [from, to] = [eye, limit(next)];
		const time = glide ? parseFloat(getComputedStyle(document.documentElement).getPropertyValue("--motion-turn")) || 0 : 0;
		if (!time) return void (eye = to);
		const start = performance.now();
		const step = (now: number) => {
			const done = Math.min(1, (now - start) / time);
			const part = 1 - (1 - done) ** 3;
			const mix = (a: number, b: number) => a + (b - a) * part;
			eye = { yaw: mix(from.yaw, to.yaw), pitch: mix(from.pitch, to.pitch), zoom: mix(from.zoom, to.zoom), center: [mix(from.center[0], to.center[0]), mix(from.center[1], to.center[1]), mix(from.center[2], to.center[2])] };
			if (done < 1) frame = requestAnimationFrame(step);
		};
		frame = requestAnimationFrame(step);
	}
	$effect(() => () => cancelAnimationFrame(frame));

	const placed = $derived.by(() => {
		const at = placesOf(memories.map(m => `${m.title} ${m.text} ${m.detail}`));
		return memories.map((memory, i) => ({ memory, at: at[i] }));
	});
	/** Picked in the list, a point comes to the front. Picked here, it is there already. */
	let own: string | null = null;
	$effect(() => {
		const target = placed.find(p => p.memory.id === selected);
		untrack(() => {
			if (target && target.memory.id !== own) look(facing(target.at, eye));
			own = selected;
		});
	});
	const spots = $derived(
		placed.map(({ memory, at }) => ({ memory, at, ...project(at, eye, width, height) })).sort((a, b) => Number(used.has(a.memory.id)) - Number(used.has(b.memory.id)) || a.near - b.near),
	);
	const told = $derived(placed.filter(p => used.has(p.memory.id)));
	const answer = $derived(told.length ? project(middleOf(told.map(p => p.at)), eye, width, height) : null);
	const lines = $derived(EDGES.map(([from, to]) => [project(from, eye, width, height), project(to, eye, width, height)]));
	/** Where words would lie over each other, the more important ones stay. */
	const labels = $derived.by(() => {
		const rank = (id: string) => (id === selected ? 3 : id === hovered ? 2 : used.has(id) ? 1 : 0);
		const taken: { x: number; y: number }[] = answer ? [answer] : [];
		return spots
			.filter(s => rank(s.memory.id))
			.sort((a, b) => rank(b.memory.id) - rank(a.memory.id) || b.near - a.near)
			.filter(s => {
				const free = taken.every(o => Math.abs(o.y - s.y) > 18 || Math.abs(o.x - s.x) > 190);
				if (free) taken.push(s);
				return free;
			});
	});
	const short = (m: Memory) => ((m.title || m.text).length > LETTERS ? `${(m.title || m.text).slice(0, LETTERS)}…` : m.title || m.text);

	function nearest(e: PointerEvent): string | null {
		const box = (e.currentTarget as Element).getBoundingClientRect();
		const found = spots
			.filter(s => !shown || shown.has(s.memory.id))
			.map(s => ({ id: s.memory.id, away: Math.hypot(s.x - e.clientX + box.left, s.y - e.clientY + box.top) }))
			.sort((a, b) => a.away - b.away)[0];
		return found && found.away <= (e.pointerType === "mouse" ? REACH.mouse : REACH.touch) ? found.id : null;
	}
	const touches = new Map<number, { x: number; y: number }>();
	let moved = 0;
	const spread = () => {
		const [a, b] = [...touches.values()];
		return Math.hypot(a.x - b.x, a.y - b.y);
	};
	function press(e: PointerEvent) {
		if (e.button) return;
		(e.currentTarget as Element).setPointerCapture?.(e.pointerId);
		if (!touches.size) moved = 0;
		touches.set(e.pointerId, { x: e.clientX, y: e.clientY });
		holding = true;
	}
	function move(e: PointerEvent) {
		const before = touches.get(e.pointerId);
		if (!before) return void (hovered = e.pointerType === "mouse" ? nearest(e) : null);
		const wide = touches.size === 2 ? spread() : 0;
		const [x, y] = [e.clientX - before.x, e.clientY - before.y];
		touches.set(e.pointerId, { x: e.clientX, y: e.clientY });
		moved += Math.hypot(x, y);
		if (wide) look({ ...eye, zoom: (eye.zoom * spread()) / wide }, false);
		else if (moved > SLIP) look({ ...eye, yaw: eye.yaw + x * PER_PIXEL, pitch: eye.pitch + y * PER_PIXEL }, false);
	}
	function release(e: PointerEvent) {
		if (!touches.delete(e.pointerId) || touches.size) return;
		holding = false;
		if (e.type !== "pointerup" || moved > SLIP) return;
		own = nearest(e);
		onpick(own);
	}
	const zoom = (times: number, glide = true) => look({ ...eye, zoom: eye.zoom * times }, glide);
	const wheel = (node: Element) => {
		const turn = (e: Event) => {
			e.preventDefault();
			zoom(Math.exp(-(e as WheelEvent).deltaY / 500), false);
		};
		node.addEventListener("wheel", turn, { passive: false });
		return () => node.removeEventListener("wheel", turn);
	};
	const keys: Record<string, () => void> = {
		ArrowLeft: () => look({ ...eye, yaw: eye.yaw - TURN }),
		ArrowRight: () => look({ ...eye, yaw: eye.yaw + TURN }),
		ArrowUp: () => look({ ...eye, pitch: eye.pitch - TURN }),
		ArrowDown: () => look({ ...eye, pitch: eye.pitch + TURN }),
		"+": () => zoom(ZOOM.step),
		"=": () => zoom(ZOOM.step),
		"-": () => zoom(1 / ZOOM.step),
		"0": () => look(START),
	};
	function key(e: KeyboardEvent) {
		if (!keys[e.key] || e.ctrlKey || e.metaKey) return;
		e.preventDefault();
		keys[e.key]();
	}
	const measure = (node: HTMLElement) => {
		const fit = () => ([width, height] = [node.clientWidth, node.clientHeight]);
		fit();
		if (typeof ResizeObserver === "undefined") return;
		const watch = new ResizeObserver(fit);
		watch.observe(node);
		return () => watch.disconnect();
	};
</script>

<div class="space" class:holding class:over={hovered !== null} {@attach measure}>
	<!-- svelte-ignore a11y_no_noninteractive_tabindex, a11y_no_noninteractive_element_interactions -->
	<svg role="application" aria-label={t("space.label", { count: String(memories.length) })} tabindex="0" onpointerdown={press} onpointermove={move} onpointerup={release} onpointercancel={release} onpointerleave={() => (hovered = null)} onkeydown={key} {@attach wheel}>
		{#each lines as [from, to], i (i)}<line class="edge" x1={from.x} y1={from.y} x2={to.x} y2={to.y} />{/each}
		{#each spots as { memory, x, y, near } (`${memory.kind}:${memory.id}`)}
			{#if answer && used.has(memory.id)}<line class="tie" x1={answer.x} y1={answer.y} x2={x} y2={y} />{/if}
			<circle class="point" class:used={used.has(memory.id)} class:selected={memory.id === selected} class:away={shown && !shown.has(memory.id)} cx={x} cy={y} style:--near={near} />
		{/each}
		{#if answer}
			<circle class="answer" cx={answer.x} cy={answer.y} />
			<text class="name answered" x={answer.x} y={answer.y}>{t("space.next")}</text>
		{/if}
		{#each labels as { memory, x, y } (`${memory.kind}:${memory.id}`)}<text class="name" class:flip={x > width / 2} {x} {y}>{short(memory)}</text>{/each}
	</svg>
	<div class="tools">
		<IconButton icon="plus" label={t("space.closer")} disabled={eye.zoom >= ZOOM.max} onclick={() => zoom(ZOOM.step)} />
		<IconButton icon="minimize" label={t("space.further")} disabled={eye.zoom <= ZOOM.min} onclick={() => zoom(1 / ZOOM.step)} />
		<IconButton icon="refresh" label={t("space.reset")} onclick={() => look(START)} />
	</div>
</div>

<style>
	.space {
		position: relative;
		height: var(--height-space);
		overflow: hidden;
		border-radius: var(--radius-card);
		background-color: var(--color-sunken);
	}
	svg {
		display: block;
		width: 100%;
		height: 100%;
		cursor: grab;
		touch-action: none;
		user-select: none;
	}
	.over svg {
		cursor: pointer;
	}
	.holding svg {
		cursor: grabbing;
	}
	.edge {
		opacity: var(--opacity-off);
		stroke: var(--color-line-strong);
		stroke-width: var(--stroke-thin);
	}
	.point {
		--big: var(--size-point);
		r: calc(var(--big) * var(--near));
		fill: var(--color-text-faint);
		fill-opacity: calc(var(--near) * var(--near) * var(--opacity-off));
	}
	.used {
		--big: var(--size-point-used);
		fill: var(--color-accent-text);
		fill-opacity: 1;
	}
	.away {
		opacity: var(--opacity-away);
	}
	.selected {
		--big: var(--size-point-used);
		fill-opacity: 1;
		stroke: var(--color-text);
		stroke-width: var(--stroke-thick);
	}
	.answer {
		r: var(--size-point-used);
		fill: var(--color-sunken);
		stroke: var(--color-accent-text);
		stroke-width: var(--stroke-thick);
		pointer-events: none;
	}
	.tie {
		opacity: var(--opacity-off);
		stroke: var(--color-accent-text);
		stroke-width: var(--stroke-thin);
	}
	.name {
		dominant-baseline: central;
		fill: var(--color-text);
		font: var(--text-caption);
		paint-order: stroke;
		pointer-events: none;
		stroke: var(--color-sunken);
		stroke-width: var(--space-4);
		translate: var(--space-10) 0;
	}
	.flip {
		text-anchor: end;
		translate: calc(-1 * var(--space-10)) 0;
	}
	.answered {
		fill: var(--color-accent-text);
	}
	.tools {
		position: absolute;
		right: var(--space-4);
		bottom: var(--space-4);
		display: flex;
	}
</style>
