<script lang="ts" generics="T extends string">
	/** One choice out of a few, wrapping where the panel is narrow. */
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
		gap: 0.125rem;
	}
	label {
		position: relative;
		display: flex;
		align-items: center;
		min-height: 1.75rem;
		padding: 0 0.625rem;
		border-radius: var(--radius-sm);
		color: var(--text-secondary);
		font-size: var(--fs-caption);
		cursor: pointer;
	}
	label:hover {
		background: var(--bg-hover);
	}
	.on {
		background: var(--bg-active);
		color: var(--text-primary);
		font-weight: var(--fw-bold);
	}
	label:focus-within:has(:focus-visible) {
		outline: 2px solid var(--focus-ring);
	}
	@media (pointer: coarse) {
		label {
			min-height: 2.25rem;
		}
	}
</style>
