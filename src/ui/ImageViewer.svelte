<script lang="ts">
	import { tick } from "svelte";
	import { t } from "$/i18n/index.svelte";
	import IconButton from "./IconButton.svelte";
	import Menu, { type MenuItem } from "./Menu.svelte";
	import { opened } from "./overlays";
	import Picture from "./Picture.svelte";

	interface Shot {
		sha256: string;
		label: string;
		/** Where it was shown, for one that only those who were there may see. */
		storyId?: string;
		channel?: string;
	}
	interface Props {
		shot: Shot;
		/** Its place among the others, when there are others to go to. */
		at?: number;
		total?: number;
		onstep?: (by: number) => void;
		onclose: () => void;
		/** What can be done with it, in a menu for the right button or a long press. */
		items?: MenuItem[];
	}
	/** One picture over the whole screen. A press on it makes it larger, and a press beside it closes it. */
	let { shot, at = 0, total = 1, onstep, onclose, items = [] }: Props = $props();
	const id = $props.id();
	const SWIPE = 48;
	const DRAG = 4;
	let dialog = $state<HTMLDialogElement>();
	let view = $state<HTMLElement>();
	/** The width it has while it is larger than the screen lets it be. */
	let zoomed = $state<number | null>(null);
	let hold: { x: number; y: number; left: number; top: number } | null = null;
	let dragged = false;

	$effect(() => {
		void shot.sha256;
		zoomed = null;
	});
	function open(element: HTMLDialogElement) {
		element.showModal();
		return opened(() => element.close());
	}
	const step = (by: number) => total > 1 && onstep?.(by);
	async function zoom(e: MouseEvent & { currentTarget: HTMLElement }) {
		if (dragged) return;
		if (zoomed) return void (zoomed = null);
		const img = e.currentTarget.querySelector("img");
		if (!img || !view) return;
		const box = img.getBoundingClientRect();
		// A press of a key has no place, so it goes to the middle.
		const [x, y] = e.detail ? [(e.clientX - box.left) / box.width, (e.clientY - box.top) / box.height] : [0.5, 0.5];
		zoomed = Math.max(img.naturalWidth, box.width * 2);
		await tick();
		view.scrollTo(x * view.scrollWidth - view.clientWidth / 2, y * view.scrollHeight - view.clientHeight / 2);
	}
	let menu = $state<Menu>();
	function onContext(e: MouseEvent) {
		if (!items.length) return;
		e.preventDefault();
		// The finger that was held is neither a swipe nor a press.
		hold = null;
		dragged = true;
		menu?.openAt(e.clientX, e.clientY);
	}
	function openMenu(e: MouseEvent & { currentTarget: HTMLElement }) {
		const { right, bottom } = e.currentTarget.getBoundingClientRect();
		menu?.openAt(right - e.currentTarget.offsetWidth, bottom);
	}
	function onkeydown(e: KeyboardEvent) {
		if (e.key !== "Escape") return;
		e.preventDefault();
		e.stopPropagation();
		dialog?.close();
	}
	function grab(e: PointerEvent) {
		dragged = false;
		if (e.isPrimary && e.button === 0 && view) hold = { x: e.clientX, y: e.clientY, left: view.scrollLeft, top: view.scrollTop };
	}
	function pull(e: PointerEvent) {
		if (!hold || !view) return;
		const [dx, dy] = [e.clientX - hold.x, e.clientY - hold.y];
		if (Math.hypot(dx, dy) > DRAG) dragged = true;
		// A finger scrolls by itself.
		if (zoomed && e.pointerType === "mouse") view.scrollTo(hold.left - dx, hold.top - dy);
	}
	function release(e: PointerEvent) {
		if (hold && !zoomed && e.pointerType !== "mouse" && Math.abs(e.clientX - hold.x) > SWIPE) step(e.clientX < hold.x ? 1 : -1);
		hold = null;
	}
</script>

<svelte:window
	onpointermove={pull}
	onpointerup={release}
	onpointercancel={() => (hold = null)}
	onkeydown={e => {
		const over = (e.target as Element).closest?.("dialog");
		if (over && over !== dialog) return;
		if (e.key === "ArrowLeft") step(-1);
		if (e.key === "ArrowRight") step(1);
	}}
/>

<!-- A browser may close the window under it with the same press of Escape, so it closes itself. -->
<dialog bind:this={dialog} {@attach open} aria-labelledby="{id}-title" {onclose} {onkeydown}>
	<header>
		<h2 id="{id}-title" class="sc-truncate">{shot.label}</h2>
		{#if total > 1}<span>{at + 1} / {total}</span>{/if}
		{#if items.length}<IconButton icon="more" label={t("pictures.menu")} aria-haspopup="menu" onclick={openMenu} />{/if}
		<IconButton icon="close" label={t("common.close")} onclick={() => dialog?.close()} />
	</header>
	<div class="stage">
		<!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
		<div class="view" class:zoomed bind:this={view} onpointerdown={grab} oncontextmenu={onContext} onclick={e => e.target === e.currentTarget && !dragged && dialog?.close()}>
			<button type="button" class="paper" aria-label={t("pictures.zoom")} aria-pressed={zoomed !== null} style:width={zoomed && `${zoomed}px`} onclick={zoom}>{#key shot.sha256}<Picture lazy={false} sha256={shot.sha256} storyId={shot.storyId} channel={shot.channel} />{/key}</button>
		</div>
		{#if total > 1}
			<div class="turn"><IconButton icon="back" label={t("pictures.previous")} onclick={() => step(-1)} /></div>
			<div class="turn on"><IconButton icon="forward" label={t("pictures.next")} onclick={() => step(1)} /></div>
		{/if}
	</div>
	<Menu bind:this={menu} unseen label={t("pictures.menu")} {items} />
</dialog>

<style>
	dialog {
		width: 100%;
		max-width: none;
		height: 100%;
		max-height: none;
		margin: 0;
		padding: var(--safe-top) var(--safe-right) var(--safe-bottom) var(--safe-left);
		border: 0;
		background-color: var(--color-picture-shade);
		color: var(--color-on-picture);
		animation: sc-fade var(--motion-enter) var(--ease-out);
	}
	dialog[open] {
		display: flex;
		flex-direction: column;
	}
	dialog::backdrop {
		background-color: var(--color-picture-shade);
		background-image: linear-gradient(var(--color-picture-shade) 0 0);
		animation: sc-fade var(--motion-enter) var(--ease-out);
	}
	/* Not for the menu, which has a surface of its own. */
	header,
	.turn {
		--color-text-soft: var(--color-on-picture);
		--color-hover: var(--color-picture-glass);
		--color-pressed: var(--color-picture-glass);
	}
	header {
		display: flex;
		flex: none;
		align-items: center;
		gap: var(--space-12);
		padding: var(--space-8) var(--space-16);
	}
	h2 {
		flex: 1;
		font: var(--text-body-strong);
	}
	header > span {
		font: var(--text-caption);
	}
	.stage {
		position: relative;
		flex: 1;
		min-height: 0;
	}
	.view {
		display: flex;
		width: 100%;
		height: 100%;
		overflow: hidden;
		container-type: size;
		touch-action: none;
	}
	.view.zoomed {
		overflow: auto;
		overscroll-behavior: contain;
		touch-action: pan-x pan-y;
	}
	.paper {
		flex: none;
		margin: auto;
		cursor: zoom-in;
	}
	.paper :global(img) {
		max-width: 100cqw;
		max-height: 100cqh;
	}
	.zoomed .paper {
		cursor: zoom-out;
	}
	.zoomed .paper :global(img) {
		width: 100%;
		max-width: none;
		max-height: none;
	}
	.turn {
		position: absolute;
		top: 50%;
		left: var(--space-16);
		border-radius: var(--radius-control);
		background-color: var(--color-picture-tint);
		translate: 0 -50%;
	}
	.on {
		right: var(--space-16);
		left: auto;
	}
</style>
