<script lang="ts">
	import type { Snippet } from "svelte";

	/** The name of a field with buttons at its right. */
	let { label, children }: { label: string; children: Snippet } = $props();
</script>

<div><span>{label}</span>{@render children()}</div>

<style>
	div {
		display: flex;
		align-items: center;
		margin-bottom: calc(-1 * var(--space-3));
		padding: 0 calc(var(--content-inset) + var(--bare-shift)) 0 var(--content-inset);
		color: var(--text-secondary);
		font-size: var(--fs-caption);
	}
	span {
		flex: 1;
	}
</style>
