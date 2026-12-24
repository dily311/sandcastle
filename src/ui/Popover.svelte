<script lang="ts">
	import type { Snippet } from "svelte";
	import BottomSheet from "./BottomSheet.svelte";
	import Icon from "./Icon.svelte";
	import IconButton from "./IconButton.svelte";
	import type { IconName } from "./icons";
	import { opened } from "./overlays";
	import { isNarrow, textScale } from "./screen";

	interface Props {
		label: string;
		icon: IconName;
		role: "menu" | "dialog";
		/** The content changes while open, so the side with more room is taken from the start. */
		changes?: boolean;
		onkeydown?: (e: KeyboardEvent, panel: HTMLElement) => void;
		/** Opens over the button when there is room, so that what is below stays readable. */
		above?: boolean;
		/** Lines up with the left side of the button. */
		start?: boolean;
		look?: "plain" | "small" | "add" | "photo";
		/** Something set inside is in force. */
		pressed?: boolean;
		/** Opened only from elsewhere, with `openAt`. */
		hidden?: boolean;
		/** What the button shows. Then it is as wide as its place, and so is the panel. */
		button?: Snippet;
		onopen?: () => void;
		children: Snippet<[close: () => void]>;
	}
	let { label, icon, role, changes = false, above: over = false, start = false, look = "plain", pressed, hidden = false, button: face, onopen, onkeydown, children }: Props = $props();
	const GAP = 4;
	const EDGE = 8;
	/** Narrower lists cut off most names. */
	const NARROWEST = 160;
	let open = $state(false);
	let sheet = $state(false);
	let button = $state<HTMLButtonElement>();
	/** Where it was asked for with the right button, in place of the button. */
	let spot = $state.raw<{ x: number; y: number } | null>(null);

	export function openAt(x: number, y: number) {
		spot = { x, y };
		sheet = isNarrow();
		open = true;
		onopen?.();
	}

	function toggle() {
		spot = null;
		sheet = isNarrow();
		open = !open;
		if (open) onopen?.();
	}
	function hide(refocus = false) {
		open = false;
		if (refocus) button?.focus({ preventScroll: true });
	}
	/** Lives in the top layer: neither a scrolling list nor a moving drawer shifts or clips it. */
	function place(panel: HTMLElement) {
		const fit = () => {
			const wide = face ? 0 : panel.offsetWidth;
			const box = spot ? new DOMRect(spot.x + wide, spot.y, 0, 0) : button!.getBoundingClientRect();
			const height = window.visualViewport?.height ?? window.innerHeight;
			const above = box.top - GAP - EDGE;
			const below = height - box.bottom - GAP - EDGE;
			const up = over ? panel.scrollHeight < above : above > below && (changes || panel.scrollHeight > below);
			const room = face ? Math.min(Math.max(box.width, NARROWEST * textScale()), window.innerWidth - 2 * EDGE) : wide;
			if (face) panel.style.width = `${room}px`;
			const right = start && !spot ? window.innerWidth - box.left - room : window.innerWidth - box.right;
			panel.style.right = `${Math.max(EDGE, Math.min(right, window.innerWidth - EDGE - room))}px`;
			panel.style.top = up ? "auto" : `${box.bottom + GAP}px`;
			panel.style.bottom = up ? `${window.innerHeight - box.top + GAP}px` : "auto";
			// Not under the system bars.
			panel.style.maxHeight = `calc(${Math.max(120, up ? above : below)}px - var(${up ? "--safe-top" : "--safe-bottom"}))`;
		};
		panel.showPopover?.();
		fit();
		// On a phone the search field would bring up the keyboard over the list.
		const search = window.matchMedia("(pointer: coarse)").matches ? null : panel.querySelector<HTMLElement>("[data-first]");
		(search ?? panel.querySelector<HTMLElement>("[aria-checked=true], [aria-selected=true]") ?? panel.querySelector("button") ?? panel).focus();
		// The keyboard covers part of the screen. That changes the room, not the place.
		const width = window.innerWidth;
		const resized = () => (window.innerWidth === width ? fit() : hide());
		window.addEventListener("resize", resized);
		window.visualViewport?.addEventListener("resize", resized);
		const forget = opened(() => hide(true));
		return () => {
			window.removeEventListener("resize", resized);
			window.visualViewport?.removeEventListener("resize", resized);
			forget();
		};
	}
	/** Something that carries the button along scrolled, so the panel would be left behind. */
	const movesButton = (e: Event) => e.target instanceof Element && e.target.contains(button ?? null);
	const inside = (e: Event, panel: Element | null) => panel?.contains(e.target as Node) || button?.contains(e.target as Node);
	let panel = $state<HTMLElement | null>(null);
</script>

<svelte:window onpointerdown={e => open && !sheet && !inside(e, panel) && hide()} onscrollcapture={e => open && !sheet && movesButton(e) && hide()} />

{#if hidden}
	<span hidden></span>
{:else if face}
	<button type="button" class="wide" aria-label={label} title={label} aria-haspopup={role} aria-expanded={open} bind:this={button} onclick={toggle}>{@render face()}<Icon name={icon} small /></button>
{:else}
	<IconButton {icon} {label} {look} aria-pressed={pressed} aria-haspopup={role} aria-expanded={open} bind:element={button} onclick={toggle} />
{/if}
{#if open && sheet}
	<BottomSheet {label} {role} {onkeydown} onclose={() => hide(true)}>{@render children(() => hide(true))}</BottomSheet>
{:else if open}
	<div
		class="panel"
		{role}
		popover="manual"
		tabindex="-1"
		aria-label={label}
		bind:this={panel}
		{@attach place}
		onkeydown={e => {
			if (e.key === "Escape") {
				e.preventDefault();
				e.stopPropagation();
				hide(true);
			} else onkeydown?.(e, e.currentTarget);
		}}
	>
		{@render children(() => hide(true))}
	</div>
{/if}

<style>
	.wide {
		display: flex;
		align-items: center;
		gap: var(--space-2);
		width: 100%;
		min-width: 0;
		height: var(--field-height);
		padding: 0 var(--space-25) 0 var(--content-inset);
		border: 1px solid var(--edge);
		border-radius: var(--radius-sm);
		background: var(--field, var(--bg-sunken));
		font-size: var(--fs-secondary);
	}
	.wide:hover {
		background: var(--bg-hover);
	}
	.wide > :global(svg) {
		color: var(--text-secondary);
	}
	.panel {
		position: fixed;
		inset: auto;
		min-width: 10rem;
		margin: 0;
		padding: var(--space-15);
		overflow-y: auto;
		overscroll-behavior: contain;
		border: 0;
		border-radius: var(--radius-md);
		background: var(--bg-raised);
		box-shadow: var(--shadow-popover);
		color: var(--text-primary);
		--field: var(--bg-field);
		--row: var(--row-height);
		--row-font: var(--fs-secondary);
	}
	.panel[role="menu"] {
		width: var(--menu-width);
	}
	.panel:focus {
		outline: 0;
	}
</style>
