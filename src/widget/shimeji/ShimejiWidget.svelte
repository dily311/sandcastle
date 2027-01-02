<script lang="ts">
	import { onMount } from "svelte";
	import { commands, type ShimejiWidgetActionV1 as Action, type ShimejiPhysicsViewV1 as Physics, type ShimejiWidgetLayoutV1_Serialize as Layout, type ShimejiWidgetRectV1 as Rect } from "$/lib/bindings";
	import { setLanguage, t } from "$/i18n/index.svelte";
	import Icon from "$/ui/Icon.svelte";
	import type { ShimejiSpritesV1_Serialize as Sprites } from "$/lib/bindings";
	import { advance, durationFor, scales, randomAction, type Pose } from "./shimejiMachine";
	import { Playback } from "./playback";

	let canvas: HTMLCanvasElement;
	let layout = $state<Layout | null>(null), envelope = $state(false);
	let menu = $derived(layout?.menuSide ?? null);
	let scale = $state(1);
	let physics: Physics = { motion: "grounded", perched: false, layoutSeq: -1 };
	let menuChanging = false;
	let pointer: number | null = null;
	let finishing = false, moveQueued = false;
	let actions = $state.raw<Sprites["customActions"]>([]);
	let custom = -1;
	let fallSince = 0;
	let pose: Pose = "walk";
	let duration = durationFor(pose);
	let since = performance.now(), facing = -1;
	let playing: Playback | undefined, loading: Playback | undefined;
	let reduced = false, disposed = false;
	let revision = -1, cycle = 0;
	let attemptRevision = -1, attempts = 0;
	let timer: number, refreshTimer: number;
	let queue = Promise.resolve();
	let replies = 0;

	function applyLayout(next: Layout | null, state: Physics) {
		if (state.layoutSeq < physics.layoutSeq) return;
		if (physics.motion === "falling" && state.motion === "grounded") change("sit");
		if (state.motion === "falling" && physics.motion !== "falling") fallSince = performance.now();
		physics = state;
		layout = next;
	}

	function send(action: Action) {
		const task = queue.then(async () => {
			// Native dragMove samples the cursor on receipt. Keep just one pending sample.
			if (action.kind === "dragMove") moveQueued = false;
			if (disposed) return null;
			try {
				const result = await commands.shimejiWidgetActionV1(action);
				if (disposed) return null;
				replies++;
				applyLayout(result.layout, result.physics);
				if (result.handled && action.kind === "setScale" && action.scale !== null) scale = action.scale;
				return result;
			} catch { return null; }
		});
		queue = task.then(() => {});
		return task;
	}
	/** The native host and regions use physical monitor-local coordinates; percentages
	 * keep the webview aligned with that exact layout even at mixed desktop DPI. */
	function rectStyle(rect: Rect | null | undefined) {
		if (!rect || !layout || !layout.width || !layout.height) return "display:none";
		const percent = (value: number, total: number) => (100 * value / total) + "%";
		return "left:" + percent(rect.left, layout.width) + ";top:" + percent(rect.top, layout.height)
			+ ";width:" + percent(rect.width, layout.width) + ";height:" + percent(rect.height, layout.height);
	}

	function change(next: Pose, index = -1) {
		custom = index;
		if (next === "walk" && pose !== "walk") facing = Math.random() < 0.5 ? -1 : 1;
		pose = next;
		duration = actions[index]?.durationMs ?? durationFor(next);
		since = performance.now();
	}

	function paused() {
		return disposed || pointer !== null || finishing || menu || menuChanging;
	}

	function pause() {
		clearTimeout(timer);
		cycle++;
	}

	async function tick(epoch: number) {
		if (paused() || !playing || epoch !== cycle) return;
		let active = false;
		try {
			if (physics.motion === "grounded") {
				const next = reduced ? "sit" : advance(pose, performance.now() - since, duration);
				if (custom >= 0) {
					if (performance.now() - since >= duration) change("walk");
				} else if (next !== pose) change(next, !reduced && next === "sit" ? randomAction(actions) : -1);
			}
			const intent = pose === "walk" && !reduced ? (facing < 0 ? "left" : "right") : "rest";
			const result = await send({ kind: "tick", intent });
			if (epoch !== cycle || paused()) return;
			if (result?.turned) facing *= -1;
			const visual = physics.motion === "falling" ? "fall" : custom >= 0 ? custom : pose;
			active = playing.draw(canvas, visual, Math.max(0, performance.now() - (visual === "fall" ? fallSince : since)), facing, reduced);
		} catch { /* A transient rendering error should only cost one frame. */ }
		finally {
			if (epoch === cycle && !paused()) {
				const fast = active || pose === "walk" || physics.motion === "falling";
				timer = window.setTimeout(() => tick(epoch), fast ? 42 : physics.perched ? 250 : 500);
			}
		}
	}

	function resume() {
		pause();
		void tick(cycle);
	}

	async function refresh() {
		const before = replies;
		try {
			const view = await commands.shimejiWidgetStateV1();
			if (disposed) return;
			setLanguage(view.language);
			envelope = view.hasEnvelope;
			// Motion can change without a region update, e.g. when releasing a drag.
			if (!menuChanging && view.physics.layoutSeq >= physics.layoutSeq
				&& (before === replies || view.physics.layoutSeq > physics.layoutSeq)) {
				const was = menu, motion = physics.motion;
				scale = view.scale ?? 1;
				applyLayout(view.layout, view.physics);
				if (menu) pause();
				else if (was || motion !== physics.motion) resume();
			}

			const freeze = view.reducedMotion;
			if (reduced !== freeze) {
				reduced = freeze;
				revision = attemptRevision = -1;
				change(freeze ? "sit" : "walk");
			}
			if (attemptRevision !== view.revision) {
				attemptRevision = view.revision;
				attempts = 0;
			}
			if (revision === view.revision || attempts >= 3) return;
			attempts++;
			const current = new Playback(view.sprites);
			loading = current;
			try {
				const { usable } = await current.load();
				if (disposed || !usable) return;
				playing?.close();
				playing = current;
				actions = view.sprites.customActions ?? [];
				revision = view.revision;
				change(freeze ? "sit" : "walk");
				resume();
			} finally {
				if (playing !== current) current.close();
				loading = undefined;
			}
		} catch {
			// Keep the last working artwork, but hide stale mail.
			envelope = false;
		}
		finally { if (!disposed) refreshTimer = window.setTimeout(refresh, 1000); }
	}

	onMount(() => {
		void refresh();
		return () => {
			disposed = true;
			clearTimeout(timer);
			clearTimeout(refreshTimer);
			loading?.close();
			playing?.close();
		};
	});

	function grab(e: PointerEvent & { currentTarget: HTMLButtonElement }) {
		if (e.button !== 0 || pointer !== null || finishing || menuChanging) return;
		if (menu) { e.preventDefault(); void closeMenu(); return; }
		e.currentTarget.setPointerCapture(e.pointerId);
		pause();
		pointer = e.pointerId;
		void send({ kind: "dragStart" });
	}
	function move(e: PointerEvent) {
		if (e.pointerId !== pointer || moveQueued) return;
		moveQueued = true;
		void send({ kind: "dragMove" });
	}
	async function finishDrag(e: PointerEvent) {
		if (e.pointerId !== pointer) return;
		pointer = null;
		finishing = true;
		try {
			const result = await send({ kind: e.type === "pointerup" ? "drop" : "cancelDrag" });
			if (!result || result.physics.motion === "dragging") await send({ kind: "cancelDrag" });
		} finally {
			finishing = false;
			change("sit");
			resume();
		}
	}
	async function closeMenu(restart = true) {
		if (!menu || menuChanging) return;
		menuChanging = true;
		try {
			await send({ kind: "closeMenu" });
		} finally {
			menuChanging = false;
			if (restart && !menu && !disposed) resume();
		}
	}
	async function toggleMenu(e: MouseEvent) {
		e.preventDefault();
		if (menuChanging || pointer !== null || finishing) return;
		if (menu) { await closeMenu(); return; }
		menuChanging = true;
		pause();
		try {
			const result = await send({ kind: "openMenu" });
			if (!result) await send({ kind: "closeMenu" });
		} finally {
			menuChanging = false;
			if (!menu && !disposed) resume();
		}
	}
	async function select(action: Action | number) {
		if (menuChanging) return;
		await closeMenu(false);
		if (menu) return;
		if (typeof action === "number") change("sit", action);
		else await send(action);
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
			onpointermove={move} onpointerup={finishDrag} onlostpointercapture={finishDrag} onpointercancel={finishDrag}>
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
			<header>{t("shimeji.size")}<button class="close" aria-label={t("shimeji.closeMenu")} onclick={() => closeMenu()}><Icon name="close" small /></button></header>
			<div class="options">
				<section aria-label={t("shimeji.size")}>
					{#each scales as size}
						<button aria-pressed={scale === size} onclick={() => select({ kind: "setScale", scale: size })}>{size}×</button>
					{/each}
				</section>
				{#each actions as a, i}
					{#if a.slot.frames.length}<button onclick={() => select(i)}><Icon name="play" small />{a.name}</button>{/if}
				{/each}
				<button onclick={() => select({ kind: "toggleMusicWidget" })}><Icon name="music" small />{t("music.widget")}</button>
				<button onclick={() => select({ kind: "hideTemporarily" })}><Icon name="hidden" small />{t("shimeji.hide")}</button>
				<button onclick={() => select({ kind: "setClickThrough" })}><Icon name="target" small />{t("shimeji.through")}</button>
				<button class="stop" onclick={() => select({ kind: "disable" })}><Icon name="stop" small />{t("shimeji.stop")}</button>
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
	header { flex: none; display: flex; align-items: center; justify-content: space-between; padding: var(--space-6) var(--space-10); color: var(--color-text-soft); font: var(--text-caption); }
	.close { display: grid; place-items: center; width: var(--height-control-small); height: var(--height-control-small); border-radius: var(--radius-small); }
	.options { flex: 1; min-height: 0; display: grid; align-content: start; gap: var(--space-2); overflow: auto; padding: 0 var(--space-6) var(--space-6); }
	.options button { display: flex; align-items: center; gap: var(--space-8); min-height: var(--height-control); padding-inline: var(--space-8); text-align: left; border-radius: var(--radius-small); font: var(--text-body); overflow-wrap: anywhere; }
	.options .stop { color: var(--color-danger-text); }
	section { display: grid; grid-template-columns: repeat(4, minmax(0, 1fr)); padding: var(--space-2); margin-bottom: var(--space-4); background: var(--color-sunken); border-radius: var(--radius-control); }
	.options section button { min-height: var(--height-control-small); justify-content: center; padding: 0; font: var(--text-caption); }
	section button[aria-pressed="true"] { background: var(--color-card); color: var(--color-accent-text); }
	.menu button:hover, .menu button:focus-visible { background: var(--color-hover); }
</style>
