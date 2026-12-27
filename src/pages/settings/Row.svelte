<script lang="ts">
	import type { Snippet } from "svelte";

	let { label, help, children }: { label: string; help?: string; children: Snippet } = $props();
</script>

<div class="row">
	<div class="text"><b>{label}</b>{#if help}<span>{help}</span>{/if}</div>
	<div class="control">{@render children()}</div>
</div>

<style>
	/* Lines part the settings of one card. */
	.row + :global(.row) {
		border-top: var(--stroke-thin) solid var(--color-line);
	}
	.row {
		display: flex;
		flex-wrap: wrap;
		align-items: center;
		justify-content: space-between;
		gap: var(--space-8) var(--space-24);
		min-height: var(--height-setting);
		padding: var(--space-6) 0;
	}
	.text {
		display: flex;
		flex: 1 1 12.5rem;
		flex-direction: column;
	}
	b {
		font: var(--text-body);
	}
	span {
		color: var(--color-text-soft);
		font: var(--text-caption);
	}
	.control {
		font: var(--text-body);
	}
</style>
