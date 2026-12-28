<script lang="ts">
	import type { Snippet } from "svelte";
	import Icon from "./Icon.svelte";
	import type { IconName } from "./icons";

	/** `icon` draws a few empty sheets with it. For places that will hold files or cards. */
	let { title, body, icon, children }: { title: string; body?: string; icon?: IconName; children?: Snippet } = $props();
</script>

<div class:drawn={icon} data-free>
	{#if icon}<span class="sheets" aria-hidden="true"><i></i><i></i><i><Icon name={icon} /></i></span>{/if}
	<h2>{title}</h2>
	{#if body}<p>{body}</p>{/if}
	{@render children?.()}
</div>

<style>
	div {
		display: grid;
		flex: 1;
		align-content: center;
		justify-items: center;
		gap: var(--space-6);
		padding: var(--space-48) var(--space-20);
		text-align: center;
	}
	/* In the middle of the page, however little else is on it. */
	:global([data-region="main"]) .drawn {
		min-height: 60vh;
	}
	.sheets {
		position: relative;
		width: var(--size-face);
		height: var(--size-face);
		margin-bottom: var(--space-16);
	}
	.sheets > i {
		position: absolute;
		inset: 0 var(--space-8);
		display: grid;
		place-items: center;
		border: var(--stroke-thin) solid var(--color-line-strong);
		border-radius: var(--radius-control);
		background-color: var(--color-background);
		color: var(--color-text-faint);
	}
	.sheets > i:first-child {
		background-color: var(--color-sunken);
		rotate: -12deg;
	}
	.sheets > i:nth-child(2) {
		background-color: var(--color-sunken);
		rotate: 8deg;
	}
	.sheets :global(.icon) {
		--box: var(--size-icon-large);
		--glyph: var(--size-icon-large);
	}
	h2 {
		font: var(--text-section);
	}
	p {
		max-width: 36ch;
		padding-bottom: var(--space-8);
		color: var(--color-text-soft);
	}
</style>
