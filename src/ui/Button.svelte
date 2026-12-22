<script lang="ts">
	import type { Snippet } from "svelte";
	import type { HTMLButtonAttributes } from "svelte/elements";

	interface Props extends HTMLButtonAttributes {
		/** One `primary` at a time on a screen. */
		look?: "primary" | "plain" | "danger";
		children: Snippet;
	}
	let { look = "plain", children, type = "button", ...rest }: Props = $props();
</script>

<button {type} class={look} {...rest}>{@render children()}</button>

<style>
	button {
		display: inline-flex;
		align-items: center;
		justify-content: center;
		gap: var(--space-2);
		min-height: var(--control-height);
		padding: 0 var(--space-3);
		border: 0;
		border-radius: var(--radius-sm);
		background: var(--bg-sunken);
		font-size: var(--fs-secondary);
		font-weight: var(--fw-medium);
		overflow-wrap: break-word;
	}
	button:hover:enabled {
		background: var(--bg-hover);
	}
	.primary,
	.primary:hover:enabled {
		background: var(--accent);
		color: var(--accent-contrast);
		font-weight: var(--fw-bold);
	}
	.danger {
		color: var(--danger);
	}
	@media (pointer: coarse) {
		button {
			min-height: var(--touch-target);
		}
	}
</style>
