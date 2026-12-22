<script lang="ts">
	import type { Snippet } from "svelte";

	/** Shared look of the inspector: small headings, label and control side by side. */
	let { children }: { children: Snippet } = $props();
</script>

<div class="panel">{@render children()}</div>

<style>
	.panel {
		display: flex;
		flex-direction: column;
		gap: var(--space-5);
		padding: var(--space-3) var(--space-4) var(--space-4);
	}
	.panel :global {
		section {
			display: flex;
			flex-direction: column;
			gap: var(--space-3);
			min-width: 0;
		}
		h2 {
			display: flex;
			align-items: center;
			justify-content: space-between;
			gap: var(--space-2);
			color: var(--text-secondary);
			font-size: var(--fs-caption);
			font-weight: var(--fw-bold);
		}
		h2 small,
		.note {
			color: var(--text-secondary);
			font-size: var(--fs-caption);
			font-weight: var(--fw-regular);
		}
		hr {
			width: 100%;
			height: 1px;
			margin: 0;
			border: 0;
			background: var(--bg-active);
		}
		.row {
			display: grid;
			grid-template-columns: 4rem minmax(0, 1fr);
			align-items: center;
			gap: var(--space-2);
			font-size: var(--fs-secondary);
		}
		.control {
			display: flex;
			align-items: center;
			gap: 0.125rem;
			min-width: 0;
		}
		.control > :first-child {
			flex: 1;
			min-width: 0;
		}
		select {
			width: 100%;
			min-width: 0;
		}
		textarea,
		input:not([type="range"], [type="checkbox"], [type="radio"], [type="search"]) {
			width: 100%;
			min-height: 2.25rem;
			padding: 0.375rem var(--space-3);
			border: 0;
			border-radius: var(--radius-sm);
			background: var(--bg-main);
			color: var(--text-primary);
			font-size: var(--fs-secondary);
			line-height: 1.6;
		}
		textarea {
			min-height: 6.5rem;
			max-height: 22rem;
			resize: vertical;
			field-sizing: content;
		}
		button[aria-label]:not(.wide) {
			width: 2rem;
			height: 2rem;
		}
		button.plain,
		button.danger {
			min-height: 2.25rem;
			background: var(--bg-main);
		}
		button.danger {
			background: var(--danger-soft);
		}
	}
</style>
