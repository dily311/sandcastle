<script lang="ts">
	import type { Snippet } from "svelte";

	let { title, body, children }: { title: string; body?: string; children?: Snippet } = $props();
</script>

<div>
	<h2>{title}</h2>
	{#if body}<p>{body}</p>{/if}
	{@render children?.()}
</div>

<style>
	div {
		display: grid;
		flex: 1;
		align-content: center;
		justify-items: center;
		gap: var(--space-6);
		padding: var(--space-48) var(--space-20);
		text-align: center;
	}
	h2 {
		font: var(--text-section);
	}
	p {
		max-width: 36ch;
		padding-bottom: var(--space-8);
		color: var(--color-text-soft);
	}
</style>
