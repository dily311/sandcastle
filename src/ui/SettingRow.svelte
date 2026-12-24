<script lang="ts">
	import type { Snippet } from "svelte";
	import Icon from "./Icon.svelte";

	/** A name with one control at the right. With `onclick` the whole row opens something. */
	interface Props {
		label: string;
		help?: string;
		/** What is set now, before the arrow of a row that opens. */
		value?: string;
		picture?: Snippet;
		/** The control goes under the name on a narrow screen, for what needs the width. */
		wide?: boolean;
		expanded?: boolean;
		onclick?: () => void;
		children?: Snippet;
	}
	let { label, help, value, picture, wide = false, expanded, onclick, children }: Props = $props();
</script>

{#snippet words()}{@render picture?.()}<span class="text"><span>{label}</span>{#if help}<small>{help}</small>{/if}</span>{/snippet}
<div class="row" class:wide>
	{#if onclick}
		<button type="button" aria-expanded={expanded} {onclick}>{@render words()}{#if value}<span class="value">{value}</span>{/if}<Icon name={expanded === undefined ? "forward" : "down"} small /></button>
	{:else}{@render words()}{/if}
	{#if children}<div class="control">{@render children()}</div>{/if}
</div>

<style>
	.row,
	button {
		display: flex;
		align-items: center;
		gap: var(--space-35);
		min-width: 0;
		min-height: var(--setting-row-height);
	}
	.row {
		font-size: var(--fs-secondary);
	}
	button {
		flex: 1;
		padding: 0;
		border: 0;
		background: transparent;
		text-align: left;
	}
	button > :global(svg) {
		color: var(--text-secondary);
		transition: transform var(--motion-fast);
	}
	button:hover :is(small, .value) {
		color: var(--text-primary);
	}
	[aria-expanded="true"] > :global(svg:last-child) {
		transform: rotate(180deg);
	}
	.text {
		display: flex;
		flex: 1;
		flex-direction: column;
		min-width: 0;
		padding: var(--space-2) 0;
		line-height: 1.45;
	}
	small,
	.value {
		color: var(--text-secondary);
		font-size: var(--fs-caption);
	}
	.value {
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
	}
	.control {
		display: flex;
		flex-shrink: 0;
		align-items: center;
		max-width: 60%;
		--select-width: 13.75rem;
	}
	.control > :global(button[aria-label]:last-child) {
		margin-right: calc((var(--icon-size) - var(--control-height)) / 2);
	}
	@media (max-width: 900px) {
		.control {
			--select-width: 10.625rem;
		}
		.wide {
			flex-wrap: wrap;
			padding-bottom: var(--space-25);
		}
		.wide .text {
			flex: 1 0 100%;
			padding-bottom: 0;
		}
		.wide .control {
			flex: 1;
			max-width: none;
		}
	}
</style>
