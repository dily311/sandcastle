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

<button type="button" class="sc-press" aria-label={label} title={label} bind:this={element} {...rest}><Icon name={icon} /></button>

<style>
	button {
		--press-ink: var(--color-text-soft);
		display: inline-flex;
		flex-shrink: 0;
		align-items: center;
		justify-content: center;
		width: var(--height-control);
		height: var(--height-control);
		border-radius: var(--radius-control);
	}
</style>
