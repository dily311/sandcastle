<script lang="ts">
	import type { Snippet } from "svelte";
	import { textScale } from "$/app/layout.svelte";
	import Icon from "./Icon.svelte";
	import IconButton from "./IconButton.svelte";
	import type { IconName } from "./icons";
	import { opened } from "./overlays";

	interface Props {
		label: string;
		icon: IconName;
		role: "menu" | "dialog";
		/** The content changes while open, so the side with more room is taken from the start. */
		changes?: boolean;
		onkeydown?: (e: KeyboardEvent, panel: HTMLElement) => void;
		/** Opens over the button when there is room, so that what is below stays readable. */
		above?: boolean;
		/** What the button shows. Then it is as wide as its place, and so is the panel. */
		button?: Snippet;
		onopen?: () => void;
		children: Snippet<[close: () => void]>;
	}
	let { label, icon, role, changes = false, above: over = false, button: face, onopen, onkeydown, children }: Props = $props();
	const GAP = 4;
	const EDGE = 8;
	/** Narrower lists cut off most names. */
	const NARROWEST = 256;
	let open = $state(false);
	let button = $state<HTMLButtonElement>();
	/** Where it was asked for with the right button, in place of the button. */
	let spot = $state.raw<{ x: number; y: number } | null>(null);

	export function openAt(x: number, y: number) {
		spot = { x, y };
		open = true;
		onopen?.();
	}

	function toggle() {
		spot = null;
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
			panel.style.right = `${Math.max(EDGE, Math.min(window.innerWidth - box.right, window.innerWidth - EDGE - room))}px`;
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

<svelte:window onpointerdown={e => open && !inside(e, panel) && hide()} onscrollcapture={e => open && movesButton(e) && hide()} />

{#if face}
	<button type="button" class="wide" aria-label={label} title={label} aria-haspopup={role} aria-expanded={open} bind:this={button} onclick={toggle}>{@render face()}<Icon name={icon} small /></button>
{:else}
	<IconButton {icon} {label} aria-haspopup={role} aria-expanded={open} bind:element={button} onclick={toggle} />
{/if}
{#if open}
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
		height: 2.25rem;
		padding: 0 0.625rem 0 var(--space-3);
		border: 0;
		border-radius: var(--radius-sm);
		background: var(--field, var(--bg-main));
		font-size: var(--fs-secondary);
		font-weight: var(--fw-medium);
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
		padding: var(--space-1);
		overflow-y: auto;
		overscroll-behavior: contain;
		border: 0;
		border-radius: var(--radius-sm);
		background: var(--bg-main);
		box-shadow: var(--shadow-popover);
		color: inherit;
	}
	.panel:focus {
		outline: 0;
	}
</style>
