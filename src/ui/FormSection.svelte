<script lang="ts">
	import type { Snippet } from "svelte";

	/** One part of a long form. Its name is a line of the Toc. */
	let { id, title, help, tools, children }: { id: string; title: string; help?: string; tools?: Snippet; children: Snippet } = $props();
</script>

<section {id} aria-labelledby="{id}-title">
	<header><h2 id="{id}-title">{title}</h2>{@render tools?.()}</header>
	{#if help}<p>{help}</p>{/if}
	{@render children()}
</section>

<style>
	section {
		display: flex;
		flex-direction: column;
		gap: var(--space-4);
	}
	header {
		display: flex;
		align-items: center;
		gap: var(--space-1);
		min-height: var(--control-height);
		padding-left: var(--content-inset);
	}
	p {
		margin-top: calc(-1 * var(--space-3));
		padding: 0 var(--content-inset);
		color: var(--text-secondary);
		font-size: var(--fs-secondary);
	}
	h2 {
		flex: 1;
		font-family: var(--font-heading);
		font-size: var(--fs-section-heading);
		font-weight: var(--fw-bold);
		line-height: 1.4;
	}
</style>
