<script lang="ts">
	import type { Snippet } from "svelte";
	import Icon from "./Icon.svelte";

	/** A titled part that folds away. `sticky` keeps the title in sight while its rows go by. */
	let { title, count, open, sticky = false, large = false, onturn, tools, children }: { title: string; count?: number; open: boolean; sticky?: boolean; /** Among the cards of a page. */ large?: boolean; onturn: () => void; tools?: Snippet; children: Snippet } = $props();
	const id = $props.id();
</script>

<div class="fold" class:large role="group" aria-labelledby={id}>
	<div class="head" class:sticky>
		<button type="button" {id} aria-expanded={open} onclick={onturn}><span>{title}</span>{#if count !== undefined}{" "}<small>{count}</small>{/if}<Icon name="down" small /></button>
		{@render tools?.()}
	</div>
	{#if open}{@render children()}{/if}
</div>

<style>
	.head {
		display: flex;
		align-items: center;
	}
	.large + :global(.large) {
		margin-top: 1.875rem;
	}
	.large button {
		flex: 0 1 auto;
		min-height: 2rem;
		padding: 0 var(--content-inset);
		color: var(--text-primary);
		font-size: var(--fs-row);
	}
	.sticky {
		position: sticky;
		z-index: 1;
		top: 0;
		background: var(--ground, var(--bg-sidebar));
	}
	button {
		display: flex;
		flex: 1;
		align-items: center;
		gap: var(--space-15);
		min-width: 0;
		min-height: var(--row-height);
		padding: 0 var(--space-2);
		border: 0;
		border-radius: var(--radius-sm);
		background: transparent;
		color: var(--text-secondary);
		font-size: var(--fs-caption);
		font-weight: var(--fw-medium);
		text-align: left;
	}
	button:hover {
		background: var(--bg-hover);
	}
	button > :global(svg) {
		transition: transform var(--motion-fast);
	}
	[aria-expanded="false"] > :global(svg) {
		transform: rotate(-90deg);
	}
	span {
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
	}
	small {
		font-weight: var(--fw-regular);
	}
</style>
