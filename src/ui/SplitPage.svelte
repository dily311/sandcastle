<script lang="ts">
	import type { Snippet } from "svelte";
	import { NARROW } from "./screen";
	import { MediaQuery } from "svelte/reactivity";

	/** A list beside what was picked from it. A narrow screen shows one of them. */
	let { label, open, wide = false, list, children }: { label: string; /** Something was picked. */ open: boolean; /** The list has faces and words. */ wide?: boolean; list: Snippet; children: Snippet } = $props();
	const narrow = new MediaQuery(NARROW.slice(1, -1));
</script>

<div class="split">
	{#if !narrow.current || !open}<nav aria-label={label} class:wide>{@render list()}</nav>{/if}
	{#if !narrow.current || open}<div class="content">{@render children()}</div>{/if}
</div>

<style>
	.split {
		display: flex;
		flex: 1;
		min-height: 0;
	}
	nav {
		display: flex;
		flex-direction: column;
		flex-shrink: 0;
		width: var(--nav-pane-width);
		min-height: 0;
		padding: 0 var(--space-4) 0 var(--page-gutter);
		overflow-y: auto;
		border-right: 1px solid var(--line);
	}
	.wide {
		width: var(--list-pane-width);
	}
	.content {
		display: flex;
		flex: 1;
		flex-direction: column;
		min-width: 0;
		min-height: 0;
	}
	@media (max-width: 900px) {
		nav,
		.wide {
			width: 100%;
			padding: 0 var(--page-gutter);
			border: 0;
		}
	}
</style>
