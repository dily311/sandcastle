<script lang="ts">
	/** A few numbers beside each other. */
	let { stats }: { stats: { label: string; value: string }[] } = $props();
</script>

<dl>
	{#each stats as stat (stat.label)}<div><dt>{stat.label}</dt><dd>{stat.value}</dd></div>{/each}
</dl>

<style>
	dl {
		display: flex;
		margin: 0;
	}
	div {
		flex: 1;
		min-width: 0;
		padding: 0 var(--content-inset);
	}
	div + div {
		border-left: 1px solid var(--line);
	}
	dt {
		color: var(--text-secondary);
		font-size: var(--fs-caption);
	}
	dd {
		margin: 0;
		font-size: var(--fs-subsection-heading);
		font-weight: var(--fw-medium);
		font-variant-numeric: tabular-nums;
	}
	@media (max-width: 900px) {
		div {
			text-align: center;
		}
	}
</style>
