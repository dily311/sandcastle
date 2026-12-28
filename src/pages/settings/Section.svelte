<script lang="ts">
	import Back from "$/app/Back.svelte";
	import type { Snippet } from "svelte";

	/** `actions` stand beside the title, in reach however long the section is. */
	let { title, lead = "", actions, children }: { title: string; lead?: string; actions?: Snippet; children: Snippet } = $props();
</script>

<header><Back /><h2>{title}</h2>{@render actions?.()}</header>
{#if lead}<p>{lead}</p>{/if}
<div>{@render children()}</div>

<style>
	header {
		position: sticky;
		z-index: var(--layer-bar);
		top: 0;
		display: flex;
		align-items: center;
		gap: var(--space-4);
		min-height: calc(var(--height-control) + var(--space-12));
		padding: var(--space-4) 0 var(--space-8);
		background-color: var(--color-background);
	}
	header > :global(button:first-child) {
		margin-left: calc(-1 * var(--bleed-icon));
	}
	div {
		display: flex;
		flex-direction: column;
		gap: var(--space-16);
		padding-top: var(--space-8);
	}
	h2 {
		flex: 1;
		font: var(--text-body-strong);
	}
	p {
		padding: 0 0 var(--space-8);
		color: var(--color-text-soft);
		font: var(--text-caption);
	}
</style>
