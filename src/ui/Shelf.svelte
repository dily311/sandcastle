<script lang="ts">
	import type { Snippet } from "svelte";
	import IconButton from "./IconButton.svelte";
	import SectionHead from "./SectionHead.svelte";

	/** One row of pictures with names. What does not fit is reached by sliding it sideways. */
	let { title, more, onmore, children }: { title: string; more?: string; onmore?: () => void; children: Snippet } = $props();
	const id = $props.id();
</script>

<section aria-labelledby={id}>
	<SectionHead {id} {title}>{#if more}<IconButton icon="forward" look="small" label={more} onclick={onmore} />{/if}</SectionHead>
	<div>{@render children()}</div>
</section>

<style>
	section {
		margin-top: var(--section-gap);
	}
	div {
		display: grid;
		grid-auto-columns: 7.5rem;
		grid-auto-flow: column;
		justify-content: start;
		gap: var(--space-35);
		overflow-x: auto;
		overscroll-behavior-x: contain;
		scrollbar-width: none;
		touch-action: pan-x pan-y;
	}
	div > :global(*) {
		display: block;
		min-width: 0;
		border-radius: var(--radius-md);
		font-size: var(--fs-secondary);
		font-weight: var(--fw-medium);
	}
	div > :global(* > span:last-child) {
		display: block;
		padding: var(--space-2) var(--content-inset) var(--space-05);
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
	}
	@media (max-width: 900px) {
		div {
			grid-auto-columns: 6.625rem;
			gap: var(--space-25);
			margin-right: calc(-1 * var(--page-gutter));
			padding-right: var(--page-gutter);
		}
	}
</style>
