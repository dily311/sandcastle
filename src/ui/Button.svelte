<script lang="ts">
	import type { Snippet } from "svelte";
	import type { HTMLButtonAttributes } from "svelte/elements";

	interface Props extends HTMLButtonAttributes {
		/** One `primary` at a time on a screen. */
		look?: "primary" | "plain" | "danger";
		small?: boolean;
		children: Snippet;
	}
	let { look = "plain", small = false, children, type = "button", ...rest }: Props = $props();
</script>

<button {type} class={look} class:small {...rest}>{@render children()}</button>

<style>
	button {
		display: inline-flex;
		flex-shrink: 0;
		align-items: center;
		justify-content: center;
		gap: var(--icon-gap);
		min-height: var(--control-height);
		padding: 0 var(--space-35);
		border: 0;
		border-radius: var(--radius-sm);
		background: var(--button, var(--bg-sunken));
		font-size: var(--fs-secondary);
		font-weight: var(--fw-control);
		overflow-wrap: break-word;
		transition: background var(--motion-fast);
	}
	button:hover:enabled {
		background: var(--bg-hover);
	}
	button:active:enabled,
	button[aria-pressed="true"] {
		background: var(--bg-active);
	}
	button.small {
		min-height: var(--control-height-sm);
		padding: 0 var(--space-25);
		font-size: var(--fs-caption);
	}
	button.primary,
	button.primary:hover:enabled,
	button.primary:active:enabled {
		min-width: 6.5rem;
		min-height: var(--control-height-lg);
		padding: 0 1.125rem;
		border-radius: var(--radius-item);
		background: var(--accent);
		color: var(--accent-contrast);
	}
	button.primary.small {
		min-width: 0;
		min-height: var(--control-height-sm);
	}
	.danger {
		color: var(--danger);
	}
</style>
