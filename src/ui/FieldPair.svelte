<script lang="ts">
	import type { Snippet } from "svelte";

	/** Short fields beside each other, where there is room. */
	let { children }: { children: Snippet } = $props();
</script>

<div>{@render children()}</div>

<style>
	div {
		display: grid;
		grid-template-columns: repeat(auto-fit, minmax(min(100%, 14rem), 1fr));
		gap: var(--space-4) var(--space-3);
	}
</style>
