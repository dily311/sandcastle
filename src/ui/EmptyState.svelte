<script lang="ts">
	import type { Snippet } from "svelte";

	let { title, body, children }: { title: string; body?: string; children?: Snippet } = $props();
</script>

<div>
	<svg viewBox="0 0 120 12" preserveAspectRatio="none" aria-hidden="true">
		<path d="M2 6c8-6 12 6 20 0s12-6 20 0 12 6 20 0 12-6 20 0 12 6 20 0 12-6 16 0" />
	</svg>
	<h2>{title}</h2>
	{#if body}<p>{body}</p>{/if}
	{@render children?.()}
</div>

<style>
	div {
		display: flex;
		flex: 1;
		flex-direction: column;
		align-items: center;
		justify-content: center;
		gap: var(--space-3);
		padding: var(--space-8) var(--space-5);
		text-align: center;
	}
	svg {
		width: 7.5rem;
		height: 0.75rem;
		fill: none;
		stroke: var(--text-secondary);
		stroke-width: 1.5;
	}
	h2 {
		font-size: var(--fs-subsection-heading);
		font-weight: var(--fw-heavy);
	}
	p {
		max-width: 36ch;
		color: var(--text-secondary);
		font-size: var(--fs-secondary);
	}
</style>
