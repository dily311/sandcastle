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
		display: grid;
		grid-auto-columns: 1fr;
		grid-auto-flow: column;
		height: var(--control-height);
		padding: 0.1875rem;
		border-radius: var(--radius-item);
		background: var(--bg-hover);
		--icon-size: var(--icon-size-sm);
	}
	label {
		position: relative;
		display: flex;
		align-items: center;
		justify-content: center;
		min-width: 0;
		padding: 0 var(--space-25);
		border-radius: var(--radius-xs);
		color: var(--text-secondary);
		font-size: var(--fs-control);
		white-space: nowrap;
		cursor: pointer;
		transition: background var(--motion-fast);
	}
	label:hover {
		color: var(--text-primary);
	}
	.on,
	.on:hover {
		background: var(--bg-main);
		color: var(--text-primary);
		font-weight: var(--fw-medium);
	}
	label:focus-within:has(:focus-visible) {
		outline: 2px solid var(--focus-ring);
		outline-offset: var(--space-05);
	}
</style>
