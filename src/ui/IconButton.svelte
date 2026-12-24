<script lang="ts">
	import type { HTMLButtonAttributes } from "svelte/elements";
	import Icon from "./Icon.svelte";
	import type { IconName } from "./icons";

	interface Props extends Omit<HTMLButtonAttributes, "aria-label" | "title"> {
		icon: IconName;
		label: string;
		/** `send` is the one filled button of a place where words are written. */
		look?: "plain" | "small" | "send";
		element?: HTMLButtonElement;
	}
	let { icon, label, look = "plain", element = $bindable(), ...rest }: Props = $props();
</script>

<button type="button" class={look} aria-label={label} title={label} bind:this={element} {...rest}><Icon name={icon} /></button>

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
		border-radius: var(--radius-item);
		background: transparent;
		color: var(--text-secondary);
		transition: background var(--motion-fast);
	}
	button:hover:enabled {
		background: var(--bg-hover);
		color: var(--text-primary);
	}
	button:active:enabled,
	button[aria-pressed="true"],
	button[aria-haspopup][aria-expanded="true"] {
		background: var(--bg-active);
		color: var(--text-primary);
	}
	.small {
		width: var(--control-height-sm);
		height: var(--control-height-sm);
		border-radius: 0.5625rem;
		--icon-size: 1rem;
	}
	button.send,
	button.send:hover:enabled,
	button.send:active:enabled {
		width: var(--composer-button);
		height: var(--composer-button);
		border-radius: var(--radius-send);
		background: var(--accent);
		color: var(--accent-contrast);
		--icon-size: 1.3125rem;
	}
</style>
