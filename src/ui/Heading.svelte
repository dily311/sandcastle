<script lang="ts">
	import type { Snippet } from "svelte";

	/** The name of a part of a page, with room for a button at its end. */
	let { title, count, children }: { title: string; count?: number; children?: Snippet } = $props();
</script>

<div data-part="section-head"><h2>{title}{#if count !== undefined}{" "}<small>{count}</small>{/if}</h2>{@render children?.()}</div>

<style>
	div {
		display: flex;
		align-items: center;
		min-height: var(--space-32);
		margin-bottom: calc(var(--space-heading) - var(--space-4));
	}
	h2 {
		flex: 1;
		font: var(--text-section);
	}
	small {
		color: var(--color-text-faint);
		font: var(--text-caption);
	}
	/* A button with words is seen as a box, and its box already stands at the end. */
	div > :global(button:not(.plain, .primary, .danger)) {
		margin-right: calc(-1 * var(--bleed-icon));
	}
</style>
