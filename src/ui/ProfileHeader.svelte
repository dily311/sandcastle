<script lang="ts">
	import type { Snippet } from "svelte";
	import { t } from "$/i18n/index.svelte";
	import Icon from "./Icon.svelte";

	/** Who a page is about: the name beside a short line, over a wide picture. A narrow screen gives the whole first look to them. */
	interface Props {
		name: string;
		intro?: string;
		tools: Snippet;
		/** Fills its box. */
		cover: Snippet;
		/** Under the name of a narrow screen. */
		numbers?: Snippet;
		oncover?: () => void;
	}
	let { name, intro, tools, cover, numbers, oncover }: Props = $props();
</script>

<header>
	<div class="line">
		<h2>{name}</h2>
		{#if intro}<p>{intro}</p>{/if}
		<div class="tools">{@render tools()}</div>
	</div>
	{#if numbers}<div class="stats">{@render numbers()}</div>{/if}
	{#if oncover}
		<button type="button" class="cover" aria-label={t("pictures.open", { name })} onclick={oncover}>{@render cover()}</button>
	{:else}<div class="cover">{@render cover()}</div>{/if}
	<div class="below">{#if intro}<p>{intro}</p>{/if}<Icon name="down" /></div>
</header>

<style>
	header {
		margin-bottom: 2.875rem;
	}
	.line {
		display: flex;
		align-items: center;
		gap: var(--space-35);
		min-height: 2.75rem;
		margin-bottom: var(--space-35);
		padding: 0 0 0 var(--content-inset);
	}
	h2 {
		min-width: 0;
		font-family: var(--font-heading);
		font-size: var(--fs-name);
		font-weight: var(--fw-bold);
		letter-spacing: -0.02em;
		line-height: 1.35;
		overflow-wrap: anywhere;
	}
	p {
		overflow: hidden;
		color: var(--text-secondary);
		font-size: var(--fs-secondary);
		text-overflow: ellipsis;
		white-space: nowrap;
	}
	.line p {
		flex: 1;
		min-width: 0;
		padding-top: var(--space-1);
	}
	.tools {
		display: flex;
		flex-shrink: 0;
		align-items: center;
		gap: var(--space-1);
		margin-left: auto;
	}
	.tools > :global(button:last-child:not([aria-label])) {
		margin-left: var(--space-2);
	}
	.cover {
		display: block;
		width: 100%;
		height: 18.75rem;
		padding: 0;
		overflow: hidden;
		border: 0;
		border-radius: var(--radius-lg);
		background: var(--bg-sunken);
	}
	button.cover {
		cursor: zoom-in;
	}
	.stats,
	.below {
		display: none;
	}
	@media (max-width: 900px) {
		header {
			display: flex;
			flex-direction: column;
			min-height: calc(100dvh - var(--topbar-height) - var(--safe-top) - var(--safe-bottom) - 4.5rem);
			margin-bottom: var(--space-6);
		}
		.line {
			flex-shrink: 0;
			margin-bottom: var(--space-2);
		}
		.line p,
		.tools {
			display: none;
		}
		.stats {
			display: block;
		}
		.cover {
			width: min(84%, 50dvh);
			height: auto;
			margin: auto;
			border-radius: var(--radius-round);
			aspect-ratio: 1;
		}
		.below {
			display: flex;
			flex-direction: column;
			align-items: center;
			gap: var(--space-3);
			padding: 0 var(--content-inset) var(--space-3);
			color: var(--text-secondary);
		}
		.below p {
			max-width: 100%;
			font-family: var(--font-story);
		}
	}
</style>
