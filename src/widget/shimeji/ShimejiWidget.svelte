<script lang="ts">
	import { onMount } from "svelte";
	import { commands, type ShimejiWidgetActionV1 as Action, type ShimejiMenuSideV1 as Side } from "$/lib/bindings";
	import { setLanguage, t } from "$/i18n/index.svelte";
	import { advance, durationFor, scales, type Pose } from "./shimejiMachine";
	import { Playback } from "./playback";

	let canvas: HTMLCanvasElement;
	let menu = $state<Side | null>(null), envelope = $state(false);
	let menuChanging = false;
	let dragging = $state(false);
	let pose: Pose = "walk";
	let duration = durationFor(pose);
	let since = performance.now(), previous = since, facing = -1;
	let playing: Playback | undefined;
	let reduced = false, disposed = false;
	let revision = -1, cycle = 0;
	let moving = false;
	let timer: number, refreshTimer: number;
	const motion = matchMedia("(prefers-reduced-motion: reduce)");
	const send = (action: Action) => commands.shimejiWidgetActionV1(action).catch(() => false);

	function change(next: Pose) {
		if (next === "walk" && pose !== "walk") facing = Math.random() < 0.5 ? -1 : 1;
		pose = next;
		duration = durationFor(next);
		previous = since = performance.now();
	}

	async function tick(epoch: number) {
		if (disposed || !playing || dragging || menu || menuChanging) return;
		const now = performance.now();
		const next = reduced ? "sit" : advance(pose, now - since, duration);
		if (next !== pose) change(next);
		const active = playing.draw(canvas, pose, Math.max(0, now - since), facing, reduced);
		const delta = Math.max(0, Math.min(now - previous, 100)) * 0.045;
		previous = now;
		if (reduced) return;
		if (pose === "walk" && delta && await send({ kind: "step", delta: facing * delta })) facing *= -1;
		if (epoch === cycle && !disposed && !dragging && !menu && !menuChanging) timer = window.setTimeout(() => tick(epoch), active || pose === "walk" ? 42 : 500);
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
			if (!menuChanging && menu !== view.menuSide) {
				menu = view.menuSide;
				if (menu) clearTimeout(timer);
				else resume();
			}
			const freeze = view.reducedMotion || motion.matches;
			if (revision !== view.revision || reduced !== freeze) {
				revision = view.revision;
				reduced = freeze;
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
		if (e.button !== 0 || dragging || menuChanging) return;
		if (menu) { e.preventDefault(); void closeMenu(); return; }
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
	async function closeMenu() {
		if (!menu || menuChanging) return;
		menuChanging = true;
		try {
			if (await commands.shimejiWidgetActionV1({ kind: "closeMenu" })) menu = null;
		} catch { /* Keep the close control available for retry. */ }
		finally { menuChanging = false; if (!menu && !disposed) resume(); }
	}
	async function toggleMenu(e: MouseEvent) {
		e.preventDefault();
		if (menuChanging || dragging) return;
		if (menu) { await closeMenu(); return; }
		menuChanging = true;
		clearTimeout(timer);
		try {
			if (await commands.shimejiWidgetActionV1({ kind: "openMenu" })) {
				const view = await commands.shimejiWidgetStateV1();
				menu = view.menuSide;
			}
		} catch {
			// Never leave an expanded window if its refreshed state could not be read.
			await send({ kind: "closeMenu" });
			menu = null;
		} finally {
			menuChanging = false;
			if (!menu && !disposed) resume();
		}
	}
	async function select(action: Action) {
		if (menuChanging) return;
		await closeMenu();
		await send(action);
		resume();
	}
	function keydown(e: KeyboardEvent) {
		if (menu && e.key === "Escape") { e.preventDefault(); void closeMenu(); }
	}
</script>

<svelte:window onkeydown={keydown} onblur={() => { if (menu) void closeMenu(); }} />
<div class="shell" class:left={menu === "left"}>
	<div class="companion">
		<button class="sprite" aria-label={t("shimeji.title")} oncontextmenu={toggleMenu} onpointerdown={grab}
			onpointermove={move} onpointerup={drop} onlostpointercapture={drop} onpointercancel={drop}>
			<canvas bind:this={canvas} width="480" height="480"></canvas>
		</button>
		{#if envelope}
			<button class="letter" aria-label={t("shimeji.open")} onclick={() => send({ kind: "clickEnvelope" })}>
				<svg viewBox="0 0 24 24" aria-hidden="true" fill="none" stroke="currentColor" stroke-width="2"><rect x="2" y="5" width="20" height="14" rx="3"/><path d="M3 7l9 6 9-6"/></svg>
			</button>
		{/if}
	</div>
	{#if menu}
		<div class="menu" class:overlay={menu === "overlay"} role="group" aria-label={t("shimeji.widgetMenu")} data-side={menu} oncontextmenu={toggleMenu}>
			<header><button class="close" aria-label={t("shimeji.closeMenu")} onclick={closeMenu}>{t("common.close")} ×</button></header>
			<div class="options">
				<section aria-label={t("shimeji.size")}>
					{#each scales as scale}
						<button onclick={() => select({ kind: "setScale", scale })}>{scale}×</button>
					{/each}
				</section>
				<button onclick={() => select({ kind: "hideTemporarily" })}>{t("shimeji.hide")}</button>
				<button onclick={() => select({ kind: "setClickThrough" })}>{t("shimeji.through")}</button>
				<button onclick={() => select({ kind: "disable" })}>{t("shimeji.stop")}</button>
			</div>
		</div>
	{/if}
</div>

<style>
	:global(body) { margin: 0; overflow: hidden; user-select: none; }
	.shell { display: flex; width: 100vw; height: 100vh; position: relative; }
	.shell.left { flex-direction: row-reverse; }
	.companion { position: relative; flex: none; width: min(100vw, 100vh); height: 100vh; }
	button { background: none; color: var(--color-text); border: none; cursor: pointer; font: var(--text-caption); padding: 0; }
	.sprite, canvas { width: 100%; height: 100%; display: block; cursor: grab; touch-action: none; }
	.sprite:active { cursor: grabbing; }
	.letter, .menu { border-radius: var(--radius-control); background: var(--color-popover); border: var(--stroke-thin) solid var(--color-line); }
	.letter { position: absolute; top: var(--space-4); right: var(--space-4); width: var(--size-avatar-item); padding: var(--space-4); color: var(--color-accent-text); }
	svg { display: block; }
	.menu { flex: 1; min-width: 0; min-height: 0; display: flex; flex-direction: column; overflow: hidden; box-sizing: border-box; }
	.menu.overlay { position: absolute; inset: var(--space-2); }
	header { flex: none; display: flex; justify-content: flex-end; padding: var(--space-2); border-bottom: var(--stroke-thin) solid var(--color-line); }
	.close { min-height: var(--height-control-small); padding-inline: var(--space-8); }
	.options { flex: 1; min-height: 0; display: grid; align-content: start; overflow: auto; padding: var(--space-2); }
	.options button { min-height: var(--height-control-small); padding-inline: var(--space-4); }
	section { display: grid; grid-template-columns: repeat(auto-fit, minmax(var(--space-32), 1fr)); }
	section button { padding-inline: var(--space-2); }
	@media (max-height: 130px) {
		.close, .options button { min-height: var(--space-20); }
	}
	.menu button:hover, .menu button:focus-visible { background: var(--color-hover); }
</style>