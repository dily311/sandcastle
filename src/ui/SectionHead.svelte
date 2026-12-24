<script lang="ts">
	import type { Snippet } from "svelte";

	/** The title of a part of a page, on the second line, with what can be done to that part at the right. */
	let { title, count, id, large = false, children }: { title: string; count?: number; id?: string; /** Part of a page that is read. */ large?: boolean; children?: Snippet } = $props();
</script>

<header>
	<h2 {id} class:large>{title}{#if count !== undefined}{" "}<small>{count.toLocaleString()}</small>{/if}</h2>
	{@render children?.()}
</header>

<style>
	header {
		display: flex;
		align-items: center;
		gap: var(--space-05);
		min-height: 2.25rem;
		margin-bottom: var(--space-2);
		padding: 0 var(--content-inset);
	}
	h2 {
		flex: 1;
		min-width: 0;
		font-size: var(--fs-subsection-heading);
		font-weight: var(--fw-medium);
	}
	.large {
		font-family: var(--font-heading);
		font-size: var(--fs-card-title);
		font-weight: var(--fw-bold);
	}
	small {
		color: var(--text-secondary);
		font-size: var(--fs-caption);
		font-weight: var(--fw-regular);
	}
	header > :global(button:last-child) {
		margin-right: calc((var(--icon-size) - var(--control-height)) / 2);
	}
	@media (max-width: 900px) {
		.large {
			font-family: inherit;
			font-weight: var(--fw-medium);
		}
	}
</style>
