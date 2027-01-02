<script lang="ts">
	import type { StoryRecordV1_Serialize as Story } from "$/lib/bindings";
	import StatusButton from "./StatusButton.svelte";
	import { untrack } from "svelte";
	import type { ResolvedStatusDisplay } from "./statusDisplays";

	/** The status button, floating over the story where it was dragged to. */
	let { story, display, index = 0 }: { story: Story; display?: ResolvedStatusDisplay; index?: number } = $props();
	const KEY = untrack(() => display ? `sandcastle.sticker:${story.id}:${display.panelId}` : "sandcastle.sticker");
	const initial = untrack(() => ({ x: index % 2 === 0 ? 1 : 0, y: Math.min(1, Math.floor(index / 2) * 0.15) }));
	/** Less than this is a press. */
	const SLOP = 6;
	const STEP = 0.05;
	const within = (n: unknown, rest: number) => (typeof n === "number" && Number.isFinite(n) ? Math.min(1, Math.max(0, n)) : rest);
	function read() {
		try {
			const saved = JSON.parse(localStorage.getItem(KEY) ?? "{}");
			return { x: within(saved?.x, initial.x), y: within(saved?.y, initial.y) };
		} catch {
			return initial;
		}
	}
	/** Shares of the free room, so that it stays in sight in a window of any size. */
	let at = $state(read());
	let area = $state<HTMLElement>();
	let sticker = $state<HTMLElement>();
	let dragged = false;
	function move(x: number, y: number) {
		at = { x: within(x, 1), y: within(y, 0) };
		localStorage.setItem(KEY, JSON.stringify(at));
	}
	const opened = () => sticker?.querySelector("[aria-expanded=true]");
	function onpointerdown(e: PointerEvent) {
		dragged = false;
		if (e.button !== 0 || opened() || !area || !sticker) return;
		const [from, room] = [{ ...at }, { x: area.clientWidth - sticker.offsetWidth, y: area.clientHeight - sticker.offsetHeight }];
		const moved = (now: PointerEvent) => {
			const [x, y] = [now.clientX - e.clientX, now.clientY - e.clientY];
			dragged ||= Math.hypot(x, y) > SLOP;
			if (dragged) move(from.x + x / Math.max(1, room.x), from.y + y / Math.max(1, room.y));
		};
		const done = () => {
			window.removeEventListener("pointermove", moved);
			window.removeEventListener("pointerup", done);
			window.removeEventListener("pointercancel", done);
		};
		window.addEventListener("pointermove", moved);
		window.addEventListener("pointerup", done);
		window.addEventListener("pointercancel", done);
	}
	function onclickcapture(e: MouseEvent) {
		if (!dragged) return;
		dragged = false;
		e.stopPropagation();
	}
	function onkeydown(e: KeyboardEvent) {
		const step = { ArrowLeft: [-STEP, 0], ArrowRight: [STEP, 0], ArrowUp: [0, -STEP], ArrowDown: [0, STEP] }[e.key];
		if (!step || opened()) return;
		e.preventDefault();
		move(at.x + step[0], at.y + step[1]);
	}
</script>

<div class="area" bind:this={area}>
	<!-- svelte-ignore a11y_no_static_element_interactions -->
	<div class="sticker sc-edge" data-region="popover" style:left="{at.x * 100}%" style:top="{at.y * 100}%" style:translate="{at.x * -100}% {at.y * -100}%" bind:this={sticker} {onpointerdown} {onclickcapture} {onkeydown}><StatusButton {story} {display} /></div>
</div>

<style>
	.area {
		position: absolute;
		z-index: var(--layer-bar);
		inset: calc(var(--height-bar) + var(--space-8)) var(--space-12) var(--space-64);
		pointer-events: none;
	}
	.sticker {
		--edge-shadow: var(--shadow-popover);
		position: absolute;
		border-radius: var(--radius-round);
		pointer-events: auto;
		/* A finger moves it. */
		touch-action: none;
	}
	.sticker > :global(button) {
		width: var(--height-button);
		height: var(--height-button);
		border-radius: inherit;
	}
	:global(:root[data-quiet]) .area {
		visibility: hidden;
	}
</style>
