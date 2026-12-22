<script lang="ts">
	import type { Snippet } from "svelte";

	let { label, help, children }: { label: string; help?: string; children: Snippet } = $props();
</script>

<div class="row">
	<div class="text"><b>{label}</b>{#if help}<span>{help}</span>{/if}</div>
	<div class="control">{@render children()}</div>
</div>

<style>
	.row {
		display: flex;
		flex-wrap: wrap;
		align-items: center;
		justify-content: space-between;
		gap: var(--space-2) var(--space-6);
		padding: var(--space-3) 0;
	}
	.text {
		display: flex;
		flex: 1 1 12.5rem;
		flex-direction: column;
	}
	b {
		font-weight: var(--fw-medium);
	}
	span {
		color: var(--text-secondary);
		font-size: var(--fs-secondary);
	}
	.control {
		font-size: var(--fs-secondary);
	}
	.control > :global(button) {
		background: var(--bg-main);
	}
</style>
