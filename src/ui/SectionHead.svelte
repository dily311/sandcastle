<script lang="ts">
	import type { Snippet } from "svelte";

	/** The title of a part of a page, on the second line, with what can be done to that part at the right. */
	let { title, count, id, children }: { title: string; count?: number; id?: string; children?: Snippet } = $props();
</script>

<header>
	<h2 {id}>{title}{#if count !== undefined}{" "}<small>{count.toLocaleString()}</small>{/if}</h2>
	{@render children?.()}
</header>

<style>
	header {
		display: flex;
		align-items: center;
		gap: var(--space-05);
		min-height: 2.25rem;
		margin-bottom: var(--space-2);
		padding: 0 var(--content-inset);
	}
	h2 {
		flex: 1;
		min-width: 0;
		font-size: var(--fs-subsection-heading);
		font-weight: var(--fw-medium);
	}
	small {
		color: var(--text-secondary);
		font-size: var(--fs-caption);
		font-weight: var(--fw-regular);
	}
	header > :global(button:last-child) {
		margin-right: calc((var(--icon-size) - var(--control-height)) / 2);
	}
</style>
