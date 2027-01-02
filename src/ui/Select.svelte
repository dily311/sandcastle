<script lang="ts" generics="T extends string">
	import Icon from "./Icon.svelte";

	let { label, value, options, onchange, disabled = false }: { label: string; value: T; options: { value: T; label: string }[]; onchange: (value: T) => void; disabled?: boolean } = $props();
</script>

<div>
	<select class="sc-pick" aria-label={label} {value} {disabled} onchange={e => onchange(e.currentTarget.value as T)}>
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
		flex: 1;
		-webkit-appearance: none;
		appearance: none;
		min-width: var(--width-tile);
		max-width: 100%;
		height: var(--height-pick, var(--height-property));
		min-height: var(--height-pick, var(--height-property));
		padding: 0 var(--space-28) 0 var(--space-10);
		border: 0;
		border-radius: var(--radius-control);
		color: inherit;
		font: inherit;
		line-height: var(--height-pick, var(--height-property));
		text-overflow: ellipsis;
	}
	select::picker-icon {
		display: none;
	}
	option {
		background-color: var(--color-popover);
		color: var(--color-text);
	}
	div > :global(.icon) {
		position: absolute;
		right: var(--space-10);
		color: var(--color-text-faint);
		pointer-events: none;
	}
</style>
