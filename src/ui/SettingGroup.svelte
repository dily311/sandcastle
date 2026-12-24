<script lang="ts">
	import type { Snippet } from "svelte";

	/** Settings that belong together, one under the other. `tools` stand beside the title. */
	let { title, tools, children }: { title?: string; tools?: Snippet; children: Snippet } = $props();
	const id = $props.id();
</script>

<section aria-labelledby={title ? id : undefined}>
	{#if title || tools}<header><h2 {id}>{title}</h2>{@render tools?.()}</header>{/if}
	<div class="card">{@render children()}</div>
</section>

<style>
	section {
		min-width: 0;
	}
	section + :global(section) {
		margin-top: var(--space-6);
	}
	header {
		display: flex;
		align-items: center;
		min-height: var(--control-height);
		padding: 0 var(--content-inset);
	}
	h2 {
		flex: 1;
		color: var(--text-tertiary);
		font-size: var(--fs-caption);
		font-weight: var(--fw-medium);
	}
	header > :global(button:last-child) {
		margin-right: calc((var(--icon-size) - var(--control-height)) / 2);
	}
	.card {
		padding: 0 var(--content-inset);
		border-radius: var(--radius-card);
		background: var(--bg-group);
		--field: var(--bg-control);
		--surface: var(--bg-group);
	}
	.card > :global(* + *) {
		border-top: 1px solid var(--line);
	}
</style>
