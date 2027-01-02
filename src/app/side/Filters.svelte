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
		gap: var(--space-2);
	}
	label {
		position: relative;
		display: flex;
		align-items: center;
		min-height: var(--height-pill);
		padding: 0 var(--space-10);
		border-radius: var(--radius-control);
		color: var(--color-text-soft);
		font: var(--text-caption);
		cursor: pointer;
	}
	label:hover {
		background-image: linear-gradient(var(--color-hover) 0 0);
	}
	.on {
		background: var(--color-selected);
		color: var(--color-on-selected);
		font-weight: var(--weight-strong);
	}
	label:focus-within:has(:focus-visible) {
		outline: var(--stroke-thick) solid var(--color-focus);
	}
	@media (pointer: coarse) {
		label {
			min-height: var(--height-property);
		}
	}
</style>
