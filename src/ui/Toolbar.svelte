<script lang="ts">
	import type { Snippet } from "svelte";
	import { t } from "$/i18n/index.svelte";
	import SearchField from "./SearchField.svelte";

	/** Stays over a list: how it is shown at the left, then the search, and the buttons at the right. */
	let { label = t("common.search"), query = $bindable(""), start, chips, children }: { label?: string; query?: string; start?: Snippet; /** Under the search on a narrow screen. */ chips?: Snippet; children?: Snippet } = $props();
</script>

<div role="toolbar" aria-label={label}>
	{@render start?.()}
	<div class="search" class:first={chips}><SearchField {label} bind:value={query} /></div>
	{#if chips}<div class="chips">{@render chips()}</div>{/if}
	{@render children?.()}
</div>

<style>
	[role="toolbar"] {
		position: sticky;
		z-index: 2;
		top: 0;
		display: flex;
		flex-wrap: wrap;
		align-items: center;
		gap: var(--space-1);
		padding-bottom: var(--space-35);
		background: var(--bg-main);
	}
	[role="toolbar"] > :global(button:first-child) {
		margin-left: var(--bare-shift);
	}
	[role="toolbar"] > :global(button:last-child) {
		margin-right: var(--bare-shift);
	}
	.search {
		display: flex;
		flex: 0 1 21.25rem;
		margin: 0 var(--space-1) 0 auto;
	}
	.search.first {
		margin-left: 0;
	}
	.chips {
		margin-right: auto;
	}
	@media (max-width: 900px) {
		.search {
			flex: 1 1 0;
			margin-left: 0;
		}
		.chips {
			order: 1;
			width: 100%;
			overflow-x: auto;
			scrollbar-width: none;
			touch-action: pan-x pan-y;
		}
		.chips > :global(*) {
			flex-wrap: nowrap;
		}
	}
</style>
