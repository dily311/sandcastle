<script lang="ts">
	import type { Snippet } from "svelte";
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
		children: Snippet<[close: () => void]>;
	}
	let { label, icon, role, changes = false, onkeydown, children }: Props = $props();
	const GAP = 4;
	const EDGE = 8;
	let open = $state(false);
	let button = $state<HTMLButtonElement>();

	function hide(refocus = false) {
		open = false;
		if (refocus) button?.focus();
	}
	/** Lives in the top layer: neither a scrolling list nor a moving drawer shifts or clips it. */
	function place(panel: HTMLElement) {
		const fit = () => {
			const box = button!.getBoundingClientRect();
			const height = window.visualViewport?.height ?? window.innerHeight;
			const above = box.top - GAP - EDGE;
			const below = height - box.bottom - GAP - EDGE;
			const up = above > below && (changes || panel.scrollHeight > below);
			panel.style.right = `${Math.max(EDGE, window.innerWidth - box.right)}px`;
			panel.style.top = up ? "auto" : `${box.bottom + GAP}px`;
			panel.style.bottom = up ? `${window.innerHeight - box.top + GAP}px` : "auto";
			// Not under the system bars.
			panel.style.maxHeight = `calc(${Math.max(120, up ? above : below)}px - var(${up ? "--safe-top" : "--safe-bottom"}))`;
		};
		panel.showPopover?.();
		fit();
		(panel.querySelector<HTMLElement>("[aria-checked=true]") ?? panel.querySelector("button"))?.focus();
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

<IconButton {icon} {label} aria-haspopup={role} aria-expanded={open} bind:element={button} onclick={() => (open = !open)} />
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
