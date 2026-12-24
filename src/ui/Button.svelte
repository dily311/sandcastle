<script lang="ts">
	import type { Snippet } from "svelte";
	import type { HTMLButtonAttributes } from "svelte/elements";

	interface Props extends HTMLButtonAttributes {
		/** One `primary` at a time on a screen. `text` gives up, `danger` takes away, `confirm` does so for good in a window that asks. */
		look?: "primary" | "plain" | "text" | "danger" | "confirm";
		/** The only big one of a page. */
		large?: boolean;
		children: Snippet;
	}
	let { look = "plain", large = false, children, type = "button", ...rest }: Props = $props();
</script>

<button {type} class={look} class:large {...rest}>{@render children()}</button>

<style>
	button {
		position: relative;
		display: inline-flex;
		flex-shrink: 0;
		align-items: center;
		justify-content: center;
		gap: var(--space-15);
		min-height: var(--control-height);
		padding: 0 var(--content-inset);
		border: 1px solid var(--edge);
		border-radius: var(--radius-sm);
		background: var(--bg-hover);
		font-size: var(--fs-control);
		font-weight: var(--fw-control);
		line-height: 1.3;
		overflow-wrap: break-word;
		transition: background var(--motion-fast);
		--icon-size: var(--icon-size-sm);
	}
	button:hover:enabled,
	button:active:enabled,
	button[aria-pressed="true"] {
		background: var(--bg-active);
	}
	.text,
	.danger {
		border-color: transparent;
		background: transparent;
	}
	.text {
		color: var(--text-secondary);
	}
	:is(.text, .danger):hover:enabled {
		background: var(--bg-hover);
	}
	.text:hover:enabled {
		color: var(--text-primary);
	}
	.danger,
	.confirm {
		color: var(--danger);
	}
	.confirm,
	.confirm:hover:enabled,
	.confirm:active:enabled {
		background: var(--danger-soft);
	}
	.primary,
	.primary:hover:enabled,
	.primary:active:enabled {
		border-color: transparent;
		background: var(--accent);
		color: var(--accent-contrast);
	}
	.large {
		min-height: var(--control-height-lg);
		padding: 0 1.125rem;
		font-size: var(--fs-row);
	}
	@media (max-width: 900px) {
		.large {
			width: 100%;
		}
		button::after {
			position: absolute;
			inset: calc((var(--control-height) - var(--touch-target)) / 2) 0;
			content: "";
		}
	}
</style>
