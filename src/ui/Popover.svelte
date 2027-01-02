<script lang="ts">
	import type { Snippet } from "svelte";
	import { textScale } from "$/app/layout.svelte";
	import Icon from "./Icon.svelte";
	import IconButton from "./IconButton.svelte";
	import type { IconName } from "./icons";
	import { opened } from "./overlays";

	interface Props {
		label: string;
		icon?: IconName;
		role: "menu" | "dialog";
		/** The content changes while open, so the side with more room is taken from the start. */
		changes?: boolean;
		/** Keep this popup open when a pointer presses outside. Escape and its trigger still close it. */
		pinned?: boolean;
		onkeydown?: (e: KeyboardEvent, panel: HTMLElement) => void;
		/** Opens over the button when there is room, so that what is below stays readable. */
		above?: boolean;
		/** What the button shows. Then it is as wide as its place, and so is the panel. */
		button?: Snippet;
		/** The panel is as wide as what is in it, and begins where the button does. */
		fit?: boolean;
		/** With `fit`: ends where the button does, for a button at the right edge. */
		end?: boolean;
		onopen?: () => void;
		children: Snippet<[close: () => void]>;
	}
	let { label, icon, role, changes = false, pinned = false, above: over = false, button: face, fit: own = false, end = false, onopen, onkeydown, children }: Props = $props();
	const GAP = 4;
	const EDGE = 8;
	/** Narrower lists cut off most names. */
	const NARROWEST = 256;
	let open = $state(false);
	let button = $state<HTMLButtonElement>();
	/** Where it was asked for with the right button, in place of the button. */
	let spot = $state.raw<{ x: number; y: number } | null>(null);
	let returnFocus: HTMLElement | undefined;

	export function openAt(x: number, y: number, focus?: HTMLElement) {
		returnFocus = focus;
		spot = { x, y };
		open = true;
		measure();
		onopen?.();
	}

	/** A small phone gets a sheet from below, except for a short word beside its button. */
	let sheet = $state(false);
	const measure = () => (sheet = !over && document.documentElement.dataset.size === "small");

	function toggle() {
		returnFocus = undefined;
		spot = null;
		open = !open;
		if (open) {
			measure();
			onopen?.();
		}
	}
	function hide(refocus = false) {
		open = false;
		if (refocus) (button ?? returnFocus)?.focus({ preventScroll: true });
		returnFocus = undefined;
	}
	/** Lives in the top layer: neither a scrolling list nor a moving drawer shifts or clips it. */
	function place(panel: HTMLElement) {
		const fit = () => {
			if (sheet) return;
			const wide = face ? 0 : panel.offsetWidth;
			const box = spot ? new DOMRect(spot.x + wide, spot.y, 0, 0) : button!.getBoundingClientRect();
			const height = window.visualViewport?.height ?? window.innerHeight;
			const above = box.top - GAP - EDGE;
			const below = height - box.bottom - GAP - EDGE;
			const up = over ? panel.scrollHeight < above : above > below && (changes || panel.scrollHeight > below);
			const room = own ? panel.offsetWidth : face ? Math.min(Math.max(box.width, NARROWEST * textScale()), window.innerWidth - 2 * EDGE) : wide;
			if (face && !own) panel.style.width = `${room}px`;
			panel.style.right = `${Math.max(EDGE, Math.min(window.innerWidth - (own && !end ? box.left + room : box.right), window.innerWidth - EDGE - room))}px`;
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
		// What is in it may grow to the side.
		const grown = own && typeof ResizeObserver !== "undefined" ? new ResizeObserver(fit) : null;
		grown?.observe(panel);
		const forget = opened(() => hide(true));
		return () => {
			grown?.disconnect();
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

<svelte:window onpointerdown={e => open && !pinned && !inside(e, panel) && hide()} onscrollcapture={e => open && movesButton(e) && hide()} />

{#if face}
	<button type="button" class="wide sc-pick" aria-label={label} title={label} aria-haspopup={role} aria-expanded={open} bind:this={button} onclick={toggle}>{@render face()}{#if icon}<Icon name={icon} small />{/if}</button>
{:else if icon}
	<IconButton {icon} {label} aria-haspopup={role} aria-expanded={open} bind:element={button} onclick={toggle} />
{/if}
{#if open}
	<div
		class={["panel sc-edge", sheet && "sheet sc-over"]}
		data-region="popover"
		{role}
		popover="manual"
		tabindex="-1"
		aria-label={label}
		bind:this={panel}
		{@attach place}
		onkeydown={e => {
			// A dialog that was opened from it closes by itself.
			const over = (e.target as Element).closest("dialog");
			if (over && e.currentTarget.contains(over)) return;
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
		gap: var(--space-8);
		width: 100%;
		min-width: 0;
		min-height: var(--height-pick, var(--height-property));
		padding: 0 var(--space-10);
		border-radius: var(--radius-control);
	}
	.wide > :global(.icon:last-child) {
		color: var(--color-text-faint);
	}
	.panel {
		--edge-shadow: var(--shadow-popover);
		position: fixed;
		inset: auto;
		min-width: var(--width-tile);
		margin: 0;
		padding: var(--space-4);
		overflow-y: auto;
		overscroll-behavior: contain;
		scrollbar-width: thin;
		border: 0;
		border-radius: var(--radius-card);
		font: var(--text-body);
		animation: sc-pop var(--motion-enter) var(--ease-out);
	}
	.panel:focus {
		outline: 0;
	}
	.sheet {
		inset: auto 0 var(--keyboard);
		width: 100%;
		max-width: none;
		max-height: calc(100% - var(--keyboard) - var(--space-24));
		padding: var(--space-12) var(--space-12) calc(var(--space-20) + var(--safe-bottom));
		border-radius: var(--radius-dialog) var(--radius-dialog) 0 0;
		animation-name: sc-sheet;
	}
</style>
