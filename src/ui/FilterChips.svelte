<script lang="ts" generics="T extends string">
	/** What of a list is shown. One out of a few, wrapping where it is narrow. */
	let { label, value, options, onchange }: { label: string; value: T; options: { value: T; label: string }[]; onchange: (value: T) => void } = $props();
	const name = $props.id();
</script>

<div role="radiogroup" aria-label={label}>
	{#each options as option (option.value)}
		<label class:on={option.value === value}><input class="sr-only" type="radio" {name} checked={option.value === value} onchange={() => onchange(option.value)} />{option.label}</label>
	{/each}
</div>

<style>
	div {
		display: flex;
		flex-wrap: wrap;
		gap: var(--space-05);
	}
	label {
		position: relative;
		display: flex;
		align-items: center;
		min-height: var(--control-height);
		padding: 0 var(--content-inset);
		border-radius: var(--radius-sm);
		color: var(--text-secondary);
		font-size: var(--fs-control);
		white-space: nowrap;
		cursor: pointer;
		transition: background var(--motion-fast);
	}
	label:hover {
		background: var(--bg-hover);
		color: var(--text-primary);
	}
	.on,
	.on:hover {
		background: var(--bg-active);
		color: var(--text-primary);
		font-weight: var(--fw-medium);
	}
	label:focus-within:has(:focus-visible) {
		outline: 2px solid var(--focus-ring);
	}
</style>
