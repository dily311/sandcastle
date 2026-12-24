<script lang="ts" generics="T extends string">
	import Icon from "./Icon.svelte";
	import type { IconName } from "./icons";

	/** `controls` is the id of the part that changes. */
	let { label, value, options, controls, onchange }: { label: string; value: T; options: { value: T; label: string; icon?: IconName }[]; controls?: string; onchange: (value: T) => void } = $props();
	let list = $state<HTMLElement>();
	function onkeydown(e: KeyboardEvent) {
		const step = { ArrowLeft: -1, ArrowRight: 1 }[e.key];
		if (!step) return;
		e.preventDefault();
		const at = (options.findIndex(o => o.value === value) + step + options.length) % options.length;
		onchange(options[at].value);
		(list?.children[at] as HTMLElement | undefined)?.focus();
	}
</script>

<div bind:this={list} role="tablist" aria-label={label} tabindex="-1" {onkeydown}>
	{#each options as option (option.value)}
		<button type="button" role="tab" aria-selected={option.value === value} aria-controls={controls} tabindex={option.value === value ? 0 : -1} aria-label={option.icon ? option.label : undefined} title={option.icon ? option.label : undefined} onclick={() => onchange(option.value)}>{#if option.icon}<Icon name={option.icon} />{:else}{option.label}{/if}</button>
	{/each}
</div>

<style>
	div {
		display: flex;
		flex-shrink: 0;
		gap: var(--space-1);
	}
	button {
		display: flex;
		flex: 0 1 auto;
		align-items: center;
		justify-content: center;
		min-width: 0;
		height: var(--control-height);
		padding: 0 var(--content-inset);
		border: 0;
		border-radius: var(--radius-sm);
		background: transparent;
		color: var(--text-secondary);
		font-size: var(--fs-control);
		white-space: nowrap;
		transition: background var(--motion-fast);
	}
	button:hover {
		background: var(--bg-hover);
	}
	[aria-selected="true"] {
		background: var(--bg-active);
		color: var(--text-primary);
		font-weight: var(--fw-medium);
	}
	div:focus {
		outline: 0;
	}
</style>
