<script lang="ts">
	import type { Snippet } from "svelte";

	/** `large` is a page that has nothing yet. `actions` stand beside each other, and the rest under them. */
	let { title, body, large = false, actions, children }: { title: string; body?: string; large?: boolean; actions?: Snippet; children?: Snippet } = $props();
</script>

<div class="empty" class:large>
	<h2>{title}</h2>
	{#if body}<p>{body}</p>{/if}
	{#if actions}<div class="actions">{@render actions()}</div>{/if}
	{@render children?.()}
</div>

<style>
	.empty {
		display: flex;
		flex: 1;
		flex-direction: column;
		align-items: center;
		justify-content: center;
		gap: var(--space-3);
		padding: var(--space-8) var(--space-5);
		text-align: center;
	}
	h2 {
		font-size: var(--fs-subsection-heading);
		font-weight: var(--fw-medium);
	}
	.large {
		gap: var(--space-5);
	}
	.large h2 {
		font-family: var(--font-story);
		font-size: var(--fs-name);
		font-weight: var(--fw-bold);
		letter-spacing: -0.02em;
	}
	.actions {
		display: flex;
		flex-wrap: wrap;
		justify-content: center;
		gap: var(--space-2);
	}
	p {
		max-width: 36ch;
		color: var(--text-secondary);
		font-size: var(--fs-secondary);
	}
</style>
