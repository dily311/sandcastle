<script lang="ts">
	import type { Snippet } from "svelte";

	let { title, children }: { title?: string; children: Snippet } = $props();
</script>

{#if title}<h3>{title}</h3>{/if}
<div>{@render children()}</div>

<style>
	h3 {
		margin: var(--space-3) 0 calc(-1 * var(--space-1));
		font-size: var(--fs-body);
		font-weight: var(--fw-bold);
	}
	div {
		--field: var(--bg-main);
		padding: var(--space-2) var(--space-5);
		border-radius: var(--radius-md);
		background: var(--bg-sunken);
		--surface: var(--bg-sunken);
	}
	@media (max-width: 900px) {
		div {
			padding: var(--space-1) var(--space-4);
		}
	}
</style>
