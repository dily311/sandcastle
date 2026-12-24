<script lang="ts">
	import type { Snippet } from "svelte";
	import { opened } from "./overlays";
	import { rem } from "./screen";

	/** Floats over picked words, or under them when there is no room. Stays a pill on a narrow screen. */
	let { label, box, below = false, onclose, children }: { label: string; box: DOMRect; /** A phone puts its own menu above the words. */ below?: boolean; onclose: () => void; children: Snippet } = $props();
	function place(pill: HTMLElement) {
		pill.showPopover?.();
		const fit = () => {
			const gap = rem() / 2;
			const above = box.top - pill.offsetHeight - gap;
			const top = below || above < gap ? box.bottom + (below ? 4 : 1) * gap : above;
			pill.style.left = `${Math.max(gap, Math.min(box.left + box.width / 2 - pill.offsetWidth / 2, window.innerWidth - pill.offsetWidth - gap))}px`;
			pill.style.top = `${Math.max(gap, Math.min(top, window.innerHeight - pill.offsetHeight - gap))}px`;
		};
		fit();
		const watch = typeof ResizeObserver === "undefined" ? null : new ResizeObserver(fit);
		watch?.observe(pill);
		const forget = opened(onclose);
		return () => {
			watch?.disconnect();
			forget();
		};
	}
</script>

<svelte:window
	onkeydown={e => {
		if (e.key !== "Escape") return;
		e.stopPropagation();
		onclose();
	}}
/>
<div data-pill role="toolbar" aria-label={label} popover="manual" {@attach place}>{@render children()}</div>

<style>
	div {
		position: fixed;
		inset: auto;
		display: flex;
		align-items: center;
		gap: var(--space-05);
		max-width: calc(100vw - 1rem);
		min-height: 2.75rem;
		margin: 0;
		padding: var(--space-1);
		border: 0;
		border-radius: var(--radius-pill);
		background: var(--bg-raised);
		box-shadow: var(--shadow-popover);
		color: var(--text-primary);
	}
	div > :global(button) {
		display: inline-flex;
		flex-shrink: 0;
		align-items: center;
		gap: var(--space-15);
		height: 2.25rem;
		padding: 0 0.6875rem;
		border: 0;
		border-radius: var(--radius-pill);
		background: transparent;
		font-size: var(--fs-caption);
		white-space: nowrap;
		transition: background var(--motion-fast);
	}
	div > :global(button:hover) {
		background: var(--bg-hover);
	}
	div > :global(button:active) {
		background: var(--bg-active);
	}
	@media (max-width: 900px) {
		div > :global(button > svg:not(:only-child)) {
			display: none;
		}
	}
</style>
