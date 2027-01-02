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

<button {type} class={["sc-press", look, look === "plain" && "sc-edge"]} data-tone={{ primary: "accent", danger: "danger-soft", plain: undefined }[look]} {...rest}>{@render children()}</button>

<style>
	button {
		display: inline-flex;
		align-items: center;
		justify-content: center;
		gap: var(--space-6);
		min-height: var(--height-button);
		padding: 0 var(--space-16);
		border-radius: var(--radius-control);
		overflow-wrap: break-word;
	}
	.plain {
		--press-rest: var(--color-button, var(--color-field));
		--edge: var(--color-control-line, var(--color-line));
	}
</style>
