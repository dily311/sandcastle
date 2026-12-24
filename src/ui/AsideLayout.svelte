<script lang="ts">
	import type { Snippet } from "svelte";

	/** Parts of a long page, one under the other, with a side that stays in sight. A narrow screen puts the side on top. */
	let { size, aside, children }: { /** `toc` has the names of the parts at the side, `edit` a picture too. */ size: "toc" | "edit"; aside?: Snippet; children: Snippet } = $props();
</script>

<div class="layout {size}">
	{#if aside}<div class="aside">{@render aside()}</div>{/if}
	<div class="parts">{@render children()}</div>
</div>

<style>
	.layout {
		display: flex;
		align-items: flex-start;
		gap: 3.5rem;
	}
	.toc {
		gap: 4.5rem;
	}
	.aside {
		position: sticky;
		top: 0;
		display: flex;
		flex-shrink: 0;
		flex-direction: column;
		gap: var(--space-4);
		width: var(--toc-width);
	}
	.edit .aside {
		width: var(--edit-side-width);
		--toc-width: 100%;
	}
	.parts {
		display: flex;
		flex: 1;
		flex-direction: column;
		gap: 3.25rem;
		min-width: 0;
	}
	@media (max-width: 900px) {
		.layout {
			flex-direction: column;
			align-items: stretch;
			gap: 0;
		}
		.aside {
			display: contents;
		}
		.parts {
			gap: var(--space-10);
		}
		.edit .parts > :global(section) {
			scroll-margin-top: 3.5rem;
		}
	}
</style>
