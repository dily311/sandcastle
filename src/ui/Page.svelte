<script lang="ts">
	import type { Snippet } from "svelte";
	import type { Attachment } from "svelte/attachments";

	/** The column a page stands in. `drop` takes files that are dropped on it. */
	let { drop, children }: { drop?: Attachment<HTMLElement> | false; children: Snippet } = $props();
</script>

<div {@attach drop}>{@render children()}</div>

<style>
	div {
		display: flex;
		flex: 1 0 auto;
		flex-direction: column;
		gap: var(--space-4);
		width: 100%;
		max-width: calc(var(--width-page) + var(--space-page) * 2);
		margin: 0 auto;
		padding: var(--space-12) var(--space-page) var(--space-64);
	}
	:global(:root:is([data-size="small"], [data-size="medium"])) div {
		padding-top: 0;
		padding-bottom: var(--space-32);
	}
</style>
