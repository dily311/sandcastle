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
		gap: var(--space-3);
		min-height: var(--control-height);
	}
	div {
		display: flex;
		flex-direction: column;
		gap: var(--space-4);
	}
	h2 {
		font-size: var(--fs-subsection-heading);
		font-weight: var(--fw-medium);
	}
	p {
		margin: var(--space-1) 0 var(--space-5);
		color: var(--text-secondary);
		font-size: var(--fs-secondary);
	}
</style>
