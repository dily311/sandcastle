<script lang="ts" generics="T extends string">
	import Icon from "./Icon.svelte";
	import type { IconName } from "./icons";

	let { label, value, options, onchange }: { label: string; value: T; options: { value: T; label: string; icon?: IconName }[]; onchange: (value: T) => void } = $props();
	const name = $props.id();
</script>

<div class="options" role="radiogroup" aria-label={label}>
		{#each options as option (option.value)}
			<label class="sc-hit" class:on={option.value === value} title={option.icon && option.label}>
				<input class="sr-only" type="radio" {name} checked={option.value === value} onchange={() => onchange(option.value)} />
				{#if option.icon}<Icon name={option.icon} /><span class="sr-only">{option.label}</span>{:else}{option.label}{/if}
			</label>
		{/each}
</div>

<style>
	.options {
		display: flex;
		padding: var(--space-2);
		border-radius: var(--radius-control);
		background-color: var(--color-input);
	}
	label {
		position: relative;
		display: flex;
		align-items: center;
		justify-content: center;
		min-height: var(--height-pill);
		padding: 0 var(--space-12);
		border-radius: calc(var(--radius-control) - var(--space-2));
		color: var(--color-text-soft);
		cursor: pointer;
	}
	.on {
		background-color: var(--color-selected);
		color: var(--color-on-selected);
		font: var(--text-body-medium);
	}
	label:focus-within:has(:focus-visible) {
		outline: var(--stroke-focus) solid var(--color-focus);
	}
</style>
