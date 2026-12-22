<script lang="ts" generics="T extends string">
	import Icon from "./Icon.svelte";
	import type { IconName } from "./icons";

	let { label, value, options, onchange }: { label: string; value: T; options: { value: T; label: string; icon?: IconName }[]; onchange: (value: T) => void } = $props();
	const name = $props.id();
</script>

<div class="options" role="radiogroup" aria-label={label}>
		{#each options as option (option.value)}
			<label class:on={option.value === value} title={option.icon && option.label}>
				<input class="sr-only" type="radio" {name} checked={option.value === value} onchange={() => onchange(option.value)} />
				{#if option.icon}<Icon name={option.icon} /><span class="sr-only">{option.label}</span>{:else}{option.label}{/if}
			</label>
		{/each}
</div>

<style>
	.options {
		display: flex;
		padding: 0.1875rem;
		border-radius: var(--radius-sm);
		background: var(--field, var(--bg-main));
	}
	label {
		position: relative;
		display: flex;
		align-items: center;
		min-height: 1.75rem;
		padding: 0 var(--space-3);
		border-radius: 0.375rem;
		color: var(--text-secondary);
		font-size: var(--fs-secondary);
		font-weight: var(--fw-medium);
		cursor: pointer;
	}
	.on {
		background: var(--bg-active);
		color: var(--text-primary);
	}
	label:focus-within:has(:focus-visible) {
		outline: 2px solid var(--focus-ring);
	}
	@media (pointer: coarse) {
		label {
			min-height: var(--touch-target);
		}
	}
</style>
