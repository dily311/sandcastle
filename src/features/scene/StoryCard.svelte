<script lang="ts">
	import { _ } from "svelte-i18n";
	import { absolute, relative } from "./time";
	import type { StorySummary } from "./types";

	let {
		story,
		selected = false,
		onopen,
	}: {
		story: StorySummary;
		selected?: boolean;
		onopen: () => void;
	} = $props();
</script>

<button
	type="button"
	class="card compact"
	class:selected
	aria-current={selected ? "true" : undefined}
	onclick={onopen}
>
	<span class="top">
		<span class="title" title={story.title}>{story.title || $_("scene.untitledStory")}</span>
	</span>
	{#if story.lastLine}
		<span class="last-line" title={story.lastLine}>{story.lastLine}</span>
	{/if}
	{#if story.at}
		<span class="bottom">
			<span class="meta">
				<time datetime={new Date(story.at).toISOString()} title={absolute(story.at)}>{relative(story.at)}</time>
			</span>
		</span>
	{:else if story.castActors?.length}
		<span class="bottom">
			<span class="meta">{story.castActors.map((a) => a.name).join(", ")}</span>
		</span>
	{/if}
</button>

<style>
	.card {
		display: flex;
		flex-direction: column;
		width: 100%;
		padding: 0;
		border: 1px solid var(--border);
		border-radius: var(--radius-md);
		background: var(--surface);
		text-align: left;
		cursor: pointer;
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
		padding: var(--space-2) var(--space-3) 0 var(--space-3);
	}
	.title {
		flex: 1;
		min-width: 0;
		font-weight: 700;
		font-size: var(--text-sm);
		color: var(--accent-text);
		white-space: nowrap;
		overflow: hidden;
		text-overflow: ellipsis;
	}
	.card:hover .title {
		text-decoration: underline;
	}
	.last-line {
		padding: 2px var(--space-3) 0 var(--space-3);
		font-size: var(--text-xs);
		color: var(--text-muted);
		white-space: nowrap;
		overflow: hidden;
		text-overflow: ellipsis;
	}
	.bottom {
		display: flex;
		align-items: center;
		justify-content: space-between;
		gap: var(--space-2);
		padding: 2px var(--space-3) var(--space-2) var(--space-3);
	}
	.meta {
		display: flex;
		align-items: center;
		gap: var(--space-3);
		font-size: var(--text-xs);
		color: var(--text-faint);
	}
	.meta time {
		cursor: help;
	}
</style>
