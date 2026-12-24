<script lang="ts">
	import type { Snippet } from "svelte";
	import Markdown from "./Markdown.svelte";

	/** Text to be read, on the second line of the page. `children` belong to it and come after. */
	let { text = "", children }: { text?: string; children?: Snippet } = $props();
</script>

<div>{#if text}<Markdown {text} />{/if}{@render children?.()}</div>

<style>
	div {
		display: flex;
		flex-direction: column;
		gap: var(--space-4);
		padding: 0 var(--content-inset);
		overflow-wrap: anywhere;
		--fs-story: var(--fs-body);
		--lh-story: var(--lh-prose);
	}
</style>
