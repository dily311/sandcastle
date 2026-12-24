<script lang="ts">
	import type { Snippet } from "svelte";

	/** The one thing to do on a page of a narrow screen, always under the thumb. */
	let { children }: { children: Snippet } = $props();
</script>

<div>{@render children()}</div>

<style>
	div {
		position: sticky;
		z-index: 2;
		bottom: 0;
		display: flex;
		margin-bottom: calc(-1 * var(--page-end));
		padding: var(--space-2) 0 calc(var(--space-3) + var(--safe-bottom));
		background: var(--bg-main);
	}
	div > :global(button) {
		flex: 1;
	}
</style>
