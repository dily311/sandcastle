<script lang="ts">
	import type { Snippet } from "svelte";

	/** `actions` stand beside the title, in reach however long the section is. */
	let { title, lead, actions, children }: { title: string; lead: string; actions?: Snippet; children: Snippet } = $props();
</script>

<header><h2>{title}</h2>{@render actions?.()}</header>
<p>{lead}</p>
<div>{@render children()}</div>

<style>
	header {
		display: flex;
		align-items: center;
		justify-content: space-between;
		gap: var(--space-12);
		min-height: var(--height-control);
	}
	div {
		display: flex;
		flex-direction: column;
		gap: var(--space-16);
	}
	h2 {
		font: var(--text-page);
	}
	p {
		margin: var(--space-4) 0 var(--space-20);
		color: var(--color-text-soft);
		font: var(--text-body);
	}
</style>
