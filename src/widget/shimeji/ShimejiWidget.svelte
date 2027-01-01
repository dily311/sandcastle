<script lang="ts">
	import { onMount } from "svelte";
	import { commands, type ShimejiWidgetActionV1 as Action, type ShimejiWidgetLayoutV1 as Layout, type ShimejiWidgetRectV1 as Rect } from "$/lib/bindings";
	import { setLanguage, t } from "$/i18n/index.svelte";
	import { advance, durationFor, scales, type Pose } from "./shimejiMachine";
	import { Playback } from "./playback";

	let canvas: HTMLCanvasElement;
	let layout = $state<Layout | null>(null), envelope = $state(false);
	let menu = $derived(layout?.menuSide ?? null);
	let scale = $state(1);
	let layoutRequest = 0;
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
	async function send(action: Action) {
		const asked = ++layoutRequest;
		try {
			const result = await commands.shimejiWidgetActionV1(action);
			if (asked === layoutRequest && !disposed) layout = result.layout;
			if (result.handled && action.kind === "setScale" && action.scale !== null) scale = action.scale;
			return result;
		} catch { return null; }
	}
	/** The native host and regions use physical monitor-local coordinates; percentages
	 * keep the webview aligned with that exact layout even at mixed desktop DPI. */
	function rectStyle(rect: Rect | null | undefined) {
		if (!rect || !layout || !layout.width || !layout.height) return "display:none";
		const percent = (value: number, total: number) => (100 * value / total) + "%";
		return "left:" + percent(rect.left, layout.width) + ";top:" + percent(rect.top, layout.height)
			+ ";width:" + percent(rect.width, layout.width) + ";height:" + percent(rect.height, layout.height);
	}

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
		if (pose === "walk" && delta && (await send({ kind: "step", delta: facing * delta }))?.turned) facing *= -1;
		if (epoch === cycle && !disposed && !dragging && !menu && !menuChanging) timer = window.setTimeout(() => tick(epoch), active || pose === "walk" ? 42 : 500);
	}

	function resume() {
		clearTimeout(timer);
		previous = performance.now();
		void tick(++cycle);
	}

	async function refresh() {
		const asked = layoutRequest;
		try {
			const view = await commands.shimejiWidgetStateV1();
			if (disposed) return;
			setLanguage(view.language);
			envelope = view.hasEnvelope;
			scale = view.scale ?? 1;
			if (!menuChanging && asked === layoutRequest) {
				const was = menu;
				layout = view.layout;
				if (!was && menu) clearTimeout(timer);
				else if (was && !menu) resume();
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
			await send({ kind: "closeMenu" });
		} finally {
			menuChanging = false;
			if (!menu && !disposed) resume();
		}
	}
	async function toggleMenu(e: MouseEvent) {
		e.preventDefault();
		if (menuChanging || dragging) return;
		if (menu) { await closeMenu(); return; }
		menuChanging = true;
		clearTimeout(timer);
		try {
			const result = await send({ kind: "openMenu" });
			if (!result) await send({ kind: "closeMenu" });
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
<div class="shell">
	<div class="companion" style={rectStyle(layout?.sprite)}>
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
		<div class="menu" style={rectStyle(layout?.menu)} role="group" aria-label={t("shimeji.widgetMenu")} data-side={menu} oncontextmenu={toggleMenu}>
			<header><button class="close" aria-label={t("shimeji.closeMenu")} onclick={closeMenu}>{t("common.close")} ×</button></header>
			<div class="options">
				<div class="group-label">{t("shimeji.size")}</div>
				<section aria-label={t("shimeji.size")}>
					{#each scales as size}
						<button aria-pressed={scale === size} onclick={() => select({ kind: "setScale", scale: size })}>{size}×</button>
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
	:global(body) { margin: 0; overflow: hidden; user-select: none; background: transparent; }
	/* CSS pointer-events is supplemental. The native OS region is what lets the
	   empty work area really pass input through to other applications. */
	.shell { width: 100vw; height: 100vh; position: relative; pointer-events: none; }
	.companion { position: absolute; pointer-events: auto; }
	button { background: none; color: var(--color-text); border: none; cursor: pointer; font: var(--text-caption); padding: 0; }
	.sprite, canvas { width: 100%; height: 100%; display: block; cursor: grab; touch-action: none; }
	.sprite:active { cursor: grabbing; }
	.letter, .menu { border-radius: var(--radius-control); background: var(--color-popover); border: var(--stroke-thin) solid var(--color-line); }
	.letter { position: absolute; top: var(--space-4); right: var(--space-4); width: var(--size-avatar-item); padding: var(--space-4); color: var(--color-accent-text); }
	svg { display: block; }
	.menu { position: absolute; min-width: 0; min-height: 0; display: flex; flex-direction: column; overflow: hidden; box-sizing: border-box; pointer-events: auto; }
	header { flex: none; display: flex; justify-content: flex-end; padding: var(--space-2); border-bottom: var(--stroke-thin) solid var(--color-line); }
	.close { min-height: var(--height-control-small); padding-inline: var(--space-8); }
	.options { flex: 1; min-height: 0; display: grid; align-content: start; gap: var(--space-2); overflow: auto; padding: var(--space-4); }
	.group-label { color: var(--color-text-soft); font: var(--text-caption); padding-inline: var(--space-4); }
	.options button { min-height: var(--space-20); padding-inline: var(--space-8); text-align: left; border-radius: var(--radius-small); font: var(--text-body); }
	section { display: grid; grid-template-columns: repeat(2, minmax(0, 1fr)); gap: var(--space-2); padding-bottom: var(--space-4); border-bottom: var(--stroke-thin) solid var(--color-line); }
	.options section button { min-height: var(--space-20); padding-inline: var(--space-2); text-align: center; font: var(--text-caption); }
	section button[aria-pressed="true"] { background: var(--color-accent-soft); }
	.menu button:hover, .menu button:focus-visible { background: var(--color-hover); }
</style>