<script lang="ts" generics="T extends string">
	import Icon from "./Icon.svelte";

	let { label, value, options, onchange }: { label: string; value: T; options: { value: T; label: string }[]; onchange: (value: T) => void } = $props();
</script>

<div>
	<select aria-label={label} {value} onchange={e => onchange(e.currentTarget.value as T)}>
		{#each options as option (option.value)}<option value={option.value}>{option.label}</option>{/each}
	</select>
	<Icon name="down" small />
</div>

<style>
	div {
		position: relative;
		display: inline-flex;
		align-items: center;
		max-width: 100%;
	}
	select {
		appearance: none;
		min-width: 10rem;
		max-width: 100%;
		height: max(var(--control-height), var(--row-height));
		padding: 0 2rem 0 var(--space-3);
		border: 0;
		border-radius: var(--radius-sm);
		background: var(--field, var(--bg-main));
		font-size: var(--fs-secondary);
		font-weight: var(--fw-medium);
		text-overflow: ellipsis;
		cursor: pointer;
	}
	div > :global(svg) {
		position: absolute;
		right: 0.625rem;
		color: var(--text-secondary);
		pointer-events: none;
	}
</style>
