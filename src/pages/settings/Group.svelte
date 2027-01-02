<script lang="ts">
	import type { Snippet } from "svelte";

	let { title, actions, children }: { title?: string; actions?: Snippet; children: Snippet } = $props();
</script>

{#if title}<h3 aria-label={actions ? title : undefined}>{title}{#if actions}<span>{@render actions()}</span>{/if}</h3>{/if}
<div>{@render children()}</div>

<style>
	h3 {
		display: flex;
		align-items: center;
		justify-content: space-between;
		margin: var(--space-12) 0 calc(-1 * var(--space-heading));
		color: var(--color-group, var(--color-label));
		font: var(--text-group, var(--text-section));
	}
	/* The title of the page already stands apart from it. */
	h3:first-child {
		margin-top: 0;
	}
	span {
		display: flex;
		gap: var(--space-4);
	}
	div {
		padding: var(--space-4) var(--inset-card);
		border-top: var(--stroke-rule) var(--style-rule) var(--color-text);
		border-radius: var(--radius-group, var(--radius-card));
		box-shadow: 0 0 0 var(--stroke-card) var(--color-card-line);
		background-color: var(--color-card);
		--color-input: var(--color-input-card);
	}
</style>
