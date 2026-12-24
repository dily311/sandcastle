<script lang="ts">
	/** A number is how much is new. Words are a state. */
	let { value, label }: { value: number | string; label?: string } = $props();
</script>

{#if value}<span class:count={typeof value === "number"} aria-label={label}>{typeof value === "number" && value > 99 ? "99+" : value}</span>{/if}

<style>
	span {
		display: inline-flex;
		flex-shrink: 0;
		align-items: center;
		justify-content: center;
		min-width: var(--badge-height);
		height: var(--badge-height);
		padding: 0 var(--space-15);
		border-radius: var(--radius-xs);
		background: var(--bg-hover);
		color: var(--text-primary);
		font-size: var(--fs-badge);
		font-weight: var(--fw-control);
		line-height: 1;
	}
	.count {
		border-radius: var(--radius-pill);
		background: var(--accent);
		color: var(--accent-contrast);
		font-weight: var(--fw-medium);
	}
</style>
