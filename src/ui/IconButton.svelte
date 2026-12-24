<script lang="ts">
	import type { HTMLButtonAttributes } from "svelte/elements";
	import Icon from "./Icon.svelte";
	import type { IconName } from "./icons";

	interface Props extends Omit<HTMLButtonAttributes, "aria-label" | "title"> {
		icon: IconName;
		label: string;
		/** `send` is the one filled button of a place where words are written. `add` is the filled one of a list or a part. `photo` lies on a picture. `heart` is a favorite, and shows it by its shape alone. */
		look?: "plain" | "small" | "send" | "add" | "photo" | "heart";
		/** On the second line of the page, at the start or the end of its row. */
		edge?: "start" | "end";
		element?: HTMLButtonElement;
	}
	let { icon, label, look = "plain", edge, element = $bindable(), ...rest }: Props = $props();
</script>

<button type="button" class="{look} {edge ?? ''}" aria-label={label} title={label} bind:this={element} {...rest}><Icon name={icon} full={look === "heart" && rest["aria-pressed"] === true} /></button>

<style>
	button {
		position: relative;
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
	.start {
		margin-left: var(--bare-shift);
	}
	.end {
		margin-right: var(--bare-shift);
	}
	.small {
		width: var(--control-height-sm);
		height: var(--control-height-sm);
	}
	button.send,
	button.send:hover:enabled,
	button.send:active:enabled {
		width: var(--composer-button);
		height: var(--composer-button);
		border-radius: var(--radius-card);
		background: var(--accent);
		color: var(--accent-contrast);
		--icon-size: var(--icon-size-lg);
	}
	button.add,
	button.add:hover:enabled,
	button.add:active:enabled,
	button.add[aria-expanded="true"] {
		background: var(--accent);
		color: var(--accent-contrast);
	}
	button.photo {
		background: var(--on-photo-button);
		color: var(--on-photo);
	}
	button.photo:is(:hover:enabled, [aria-expanded="true"]) {
		background: var(--on-photo-button-hover);
		color: var(--on-photo);
	}
	button.heart,
	button.heart:hover:enabled,
	button.heart[aria-pressed="true"] {
		background: transparent;
	}
	button.heart[aria-pressed="true"] {
		color: var(--favorite);
	}
	@media (max-width: 900px) {
		button::after {
			position: absolute;
			inset: calc((var(--control-height) - var(--touch-target)) / 2) 0;
			content: "";
		}
	}
</style>
