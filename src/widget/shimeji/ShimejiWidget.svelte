<script lang="ts">
	import { onMount } from "svelte";
	import { commands, type ShimejiWidgetActionV1 as Action } from "$/lib/bindings";
	import { setLanguage, t } from "$/i18n/index.svelte";
	import { advance, scales, type Pose } from "./shimejiMachine";
	import { Playback } from "./playback";

	let canvas: HTMLCanvasElement;
	let menu = $state(false), envelope = $state(false);
	let dragging = $state(false);
	let pose: Pose = "walk";
	let since = performance.now(), previous = since, facing = -1;
	let playing: Playback | undefined;
	let reduced = false, disposed = false;
	let revision = -1, cycle = 0;
	let moving = false;
	let timer: number, refreshTimer: number;
	const motion = matchMedia("(prefers-reduced-motion: reduce)");
	const send = (action: Action) => commands.shimejiWidgetActionV1(action).catch(() => false);

	function change(next: Pose) {
		pose = next;
		previous = since = performance.now();
	}

	async function tick(epoch: number) {
		if (disposed || !playing || dragging || menu) return;
		const now = performance.now();
		const next = reduced ? "sit" : advance(pose, now - since);
		if (next !== pose) change(next);
		const active = playing.draw(canvas, pose, Math.max(0, now - since), facing, reduced);
		const delta = Math.max(0, Math.min(now - previous, 100)) * 0.032;
		previous = now;
		if (reduced || (pose === "sleep" && !active)) return;
		if (pose === "walk" && delta && await send({ kind: "step", delta: facing * delta })) facing *= -1;
		if (epoch === cycle && !disposed && !dragging && !menu) timer = window.setTimeout(() => tick(epoch), active || pose === "walk" ? 42 : 500);
	}

	function resume() {
		clearTimeout(timer);
		previous = performance.now();
		void tick(++cycle);
	}

	async function refresh() {
		try {
			const view = await commands.shimejiWidgetStateV1();
			if (disposed) return;
			setLanguage(view.language);
			envelope = view.hasEnvelope;
			const freeze = view.reducedMotion || motion.matches;
			if (revision !== view.revision || reduced !== freeze) {
				revision = view.revision;
				reduced = freeze;
				menu = false;
				clearTimeout(timer);
				playing?.close();
				const current = new Playback(view.sprites);
				playing = current;
				await current.load();
				if (!disposed && playing === current) {
					change(freeze ? "sit" : "walk");
					resume();
				}
			}
		} catch { envelope = false; }
		finally { if (!disposed) refreshTimer = window.setTimeout(refresh, 1000); }
	}

	onMount(() => {
		void refresh();
		return () => {
			disposed = true;
			clearTimeout(timer);
			clearTimeout(refreshTimer);
			playing?.close();
		};
	});

	function grab(e: PointerEvent & { currentTarget: HTMLButtonElement }) {
		if (e.button !== 0 || menu || dragging) return;
		e.currentTarget.setPointerCapture(e.pointerId);
		clearTimeout(timer);
		dragging = true;
		void send({ kind: "dragStart" });
	}
	async function move() {
		if (!dragging || moving) return;
		moving = true;
		await send({ kind: "dragMove" });
		moving = false;
	}
	function drop() {
		if (!dragging) return;
		dragging = false;
		void send({ kind: "drop" });
		change("sit");
		resume();
	}
	function toggleMenu(e: MouseEvent) {
		e.preventDefault();
		menu = !menu;
		if (menu) clearTimeout(timer);
		else resume();
	}
	async function select(action: Action) {
		menu = false;
		await send(action);
		resume();
	}
</script>

<button class="sprite" aria-label={t("shimeji.title")} oncontextmenu={toggleMenu} onpointerdown={grab}
	onpointermove={move}
	onpointerup={drop} onlostpointercapture={drop} onpointercancel={drop}>
	<canvas bind:this={canvas} width="480" height="480"></canvas>
</button>
{#if envelope}
	<button class="letter" aria-label={t("shimeji.open")} onclick={() => send({ kind: "clickEnvelope" })}>
		<svg viewBox="0 0 24 24" aria-hidden="true" fill="none" stroke="currentColor" stroke-width="2"><rect x="2" y="5" width="20" height="14" rx="3"/><path d="M3 7l9 6 9-6"/></svg>
	</button>
{/if}
{#if menu}
	<div role="group" aria-label={t("shimeji.title")} oncontextmenu={toggleMenu}>
		<section aria-label={t("shimeji.size")}>
			{#each scales as scale}
				<button onclick={() => select({ kind: "setScale", scale })}>{scale}×</button>
			{/each}
		</section>
		<button onclick={() => select({ kind: "hideTemporarily" })}>{t("shimeji.hide")}</button>
		<button onclick={() => select({ kind: "setClickThrough" })}>{t("shimeji.through")}</button>
		<button onclick={() => select({ kind: "disable" })}>{t("shimeji.stop")}</button>
	</div>
{/if}

<style>
	:global(body) { margin: 0; overflow: hidden; user-select: none; }
	button { background: none; color: var(--color-text); border: none; cursor: pointer; font: var(--text-caption); padding: 0; }
	.sprite, canvas { width: 100vw; height: 100vh; display: block; cursor: grab; touch-action: none; }
	.sprite:active { cursor: grabbing; }
	.letter, div { position: absolute; border-radius: var(--radius-control); background: var(--color-popover); border: var(--stroke-thin) solid var(--color-line); }
	.letter { top: var(--space-4); right: var(--space-4); width: var(--size-avatar-item); padding: var(--space-4); color: var(--color-accent-text); }
	svg { display: block; }
	div { inset: var(--space-2); display: grid; overflow: auto; }
	section { display: grid; grid-template-columns: 1fr 1fr; }
	div button:hover { background: var(--color-hover); }
</style>
