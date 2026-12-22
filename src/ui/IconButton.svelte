<script lang="ts">
	import type { HTMLButtonAttributes } from "svelte/elements";
	import Icon from "./Icon.svelte";
	import type { IconName } from "./icons";

	interface Props extends Omit<HTMLButtonAttributes, "aria-label" | "title"> {
		icon: IconName;
		label: string;
		element?: HTMLButtonElement;
	}
	let { icon, label, element = $bindable(), ...rest }: Props = $props();
</script>

<button type="button" aria-label={label} title={label} bind:this={element} {...rest}><Icon name={icon} /></button>

<style>
	button {
		display: inline-flex;
		flex-shrink: 0;
		align-items: center;
		justify-content: center;
		width: var(--control-height);
		height: var(--control-height);
		padding: 0;
		border: 0;
		border-radius: var(--radius-sm);
		background: transparent;
		color: var(--text-secondary);
	}
	button:hover:enabled {
		background: var(--bg-hover);
		color: var(--text-primary);
	}
	@media (pointer: coarse) {
		button {
			width: var(--touch-target);
			height: var(--touch-target);
		}
	}
</style>
