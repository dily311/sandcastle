<script lang="ts">
	import type { Snippet } from "svelte";

	/** Keeps the two lines every page stands on. The scrollbar stays at the edge of the window. */
	let { width = "full", element = $bindable(), onscroll, children }: { width?: "full" | "profile" | "read" | "edit"; element?: HTMLElement; onscroll?: (e: Event & { currentTarget: HTMLElement }) => void; children: Snippet } = $props();
</script>

<div class="page" bind:this={element} {onscroll}><div class="inside {width}">{@render children()}</div></div>

<style>
	.page {
		flex: 1;
		min-width: 0;
		min-height: 0;
		overflow-y: auto;
	}
	.inside {
		display: flow-root;
		min-height: 100%;
		margin: 0 auto;
		padding: 0 var(--page-gutter) var(--page-end);
		--page-end: 4.5rem;
	}
	.profile {
		max-width: calc(var(--profile-max-width) + 2 * var(--page-gutter));
	}
	.read {
		max-width: calc(var(--narrative-max-width) + 2 * var(--page-gutter));
	}
	.edit {
		max-width: calc(var(--edit-side-width) + 3.5rem + var(--edit-max-width) + 2 * var(--page-gutter));
	}
</style>
