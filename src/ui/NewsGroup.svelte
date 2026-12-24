<script lang="ts">
	import type { Snippet } from "svelte";
	import IconButton from "./IconButton.svelte";
	import SectionHead from "./SectionHead.svelte";

	/** A few lines of news on a card of their own, with the way to the rest of them. */
	let { title, more, onmore, children }: { title: string; more: string; onmore: () => void; children: Snippet } = $props();
	const id = $props.id();
</script>

<section aria-labelledby={id}>
	<SectionHead {id} {title}><IconButton icon="forward" look="small" label={more} onclick={onmore} /></SectionHead>
	{@render children()}
</section>

<style>
	section {
		flex: 1;
		min-width: 0;
		padding: var(--space-15) 0 var(--space-25);
		border-radius: var(--radius-md);
		background: var(--bg-group);
	}
	section > :global(header) {
		margin: 0;
	}
</style>
