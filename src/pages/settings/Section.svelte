<script lang="ts">
	import Back from "$/app/Back.svelte";
	import type { Snippet } from "svelte";
	import type { Attachment } from "svelte/attachments";

	/** `actions` stand beside the title, in reach however long the section is. `drop` takes files. */
	let { title, lead = "", drop, actions, children }: { title: string; lead?: string; drop?: Attachment<HTMLElement>; actions?: Snippet; children: Snippet } = $props();
</script>

<header><Back /><h2 class="sr-only">{title}</h2>{@render actions?.()}</header>
{#if lead}<p>{lead}</p>{/if}
<div {@attach drop}>{@render children()}</div>

<style>
	header {
		position: sticky;
		z-index: var(--layer-bar);
		top: 0;
		display: flex;
		align-items: center;
		gap: var(--space-8);
		min-height: calc(var(--height-control) + var(--space-12));
		padding: var(--space-4) 0 var(--space-8);
		background-color: var(--color-background);
	}
	/* However many buttons stand in it, the line is as high and the title as far down. */
	header > :global(button) {
		--height-button: var(--height-control);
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
