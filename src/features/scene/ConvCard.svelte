<script lang="ts">
	import { _ } from "svelte-i18n";
	import { absolute, relative } from "./time";
	import type { StorySummary } from "./types";

	interface Props {
		story: StorySummary;
		selected?: boolean;
		compact?: boolean;
		onopen: () => void;
	}

	let { story, selected = false, compact = false, onopen }: Props = $props();

	const title = $derived(story.title || $_("convCard.untitled"));
	const castNames = $derived((story.castActors ?? []).map((a) => a.name).filter(Boolean).join(" · "));
</script>

<div class="card" class:selected class:compact>
	<div class="top">
		<button
			type="button"
			class="title"
			aria-current={selected ? "true" : undefined}
			onclick={onopen}
			{title}
		>
			{title}
		</button>
	</div>
	<div class="bottom">
		<span class="meta">
			{#if story.at}
				<time title={absolute(story.at)}>{relative(story.at)}</time>
			{/if}
			{#if castNames}
				<span class="cast">{castNames}</span>
			{/if}
		</span>
	</div>
</div>

<style>
	.card {
		display: flex;
		flex-direction: column;
		border: 1px solid var(--border);
		border-radius: var(--radius-md);
		background: var(--surface);
		transition:
			border-color var(--duration-fast) var(--ease),
			box-shadow var(--duration-fast) var(--ease);
	}
	.card:hover {
		border-color: var(--border-strong);
		box-shadow: var(--shadow-sm);
	}
	.card.selected {
		border-color: var(--accent);
		box-shadow: 0 0 0 1px var(--accent);
	}
	.top {
		display: flex;
		align-items: center;
		gap: var(--space-2);
		padding: var(--space-3) var(--space-2) var(--space-2) var(--space-4);
	}
	.title {
		flex: 1;
		min-width: 0;
		padding: 0;
		border: none;
		background: none;
		text-align: left;
		font-weight: 700;
		font-size: var(--text-lg);
		color: var(--accent-text);
		white-space: nowrap;
		overflow: hidden;
		text-overflow: ellipsis;
		cursor: pointer;
	}
	.title:hover {
		text-decoration: underline;
	}
	.bottom {
		display: flex;
		align-items: center;
		justify-content: space-between;
		gap: var(--space-2);
		padding: 0 var(--space-2) var(--space-2) var(--space-4);
	}
	.meta {
		display: flex;
		align-items: center;
		gap: var(--space-3);
		min-width: 0;
		font-size: var(--text-sm);
		color: var(--text-faint);
	}
	.meta time {
		flex: none;
		cursor: help;
	}
	.cast {
		min-width: 0;
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
	}
	.compact .top {
		padding: var(--space-2) var(--space-2) 0 var(--space-3);
	}
	.compact .title {
		font-size: var(--text-sm);
	}
	.compact .bottom {
		padding: 0 var(--space-2) var(--space-2) var(--space-3);
	}
	.compact .meta {
		font-size: var(--text-xs);
	}
</style>
