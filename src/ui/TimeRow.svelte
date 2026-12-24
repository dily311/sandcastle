<script lang="ts">
	let { time, title, detail }: { time: string; title: string; detail?: string } = $props();
</script>

<div><time>{time}</time><span><b>{title}</b>{#if detail}<small>{detail}</small>{/if}</span></div>

<style>
	div {
		display: grid;
		grid-template-columns: 3.25rem minmax(0, 1fr);
		align-items: baseline;
		gap: 0 var(--space-3);
		padding: var(--space-15) var(--content-inset);
		font-size: var(--fs-secondary);
	}
	time {
		color: var(--text-secondary);
		font-variant-numeric: tabular-nums;
	}
	span {
		display: flex;
		flex-direction: column;
		min-width: 0;
	}
	b {
		font-weight: var(--fw-control);
	}
	small {
		color: var(--text-secondary);
		font-size: var(--fs-caption);
	}
</style>
