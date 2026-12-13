<script lang="ts">
	import { _ } from "svelte-i18n";
	import { PanelLeft, Plus } from "@lucide/svelte";
	import { IconButton } from "$shared/ui";
	import StoryCard from "./StoryCard.svelte";
	import type { StorySummary } from "./types";

	let {
		stories,
		activeStoryId,
		onopen,
		oncreate,
		onclose,
	}: {
		stories: StorySummary[];
		activeStoryId: string | null;
		onopen: (id: string) => void;
		oncreate: () => void;
		onclose: () => void;
	} = $props();
</script>

<aside class="convs sc-conv-list" aria-label={$_("scene.storyListAria")}>
	<div class="convs-head">
		<IconButton label={$_("scene.closeListAria")} size="sm" variant="soft" onclick={onclose}><PanelLeft /></IconButton>
		<span class="heading">{$_("scene.storyListTitle")}</span>
		<span class="spacer"></span>
		<IconButton label={$_("scene.newStoryAria")} size="sm" variant="soft" onclick={oncreate}><Plus /></IconButton>
	</div>
	<div class="convs-list">
		{#each stories as story (story.id)}
			<StoryCard {story} selected={story.id === activeStoryId} onopen={() => onopen(story.id)} />
		{:else}
			<p class="none">{$_("scene.noStories")}</p>
		{/each}
	</div>
</aside>

<style>
	.convs {
		display: flex;
		flex-direction: column;
		min-height: 0;
		border-right: 1px solid var(--border);
		background: var(--bg);
	}
	.convs-head {
		display: flex;
		align-items: center;
		gap: var(--space-2);
		padding: var(--space-3) var(--space-3) var(--space-2);
	}
	.heading {
		font-size: var(--text-sm);
		font-weight: 600;
		color: var(--text-muted);
	}
	.spacer {
		flex: 1;
	}
	.convs-list {
		flex: 1;
		display: flex;
		flex-direction: column;
		gap: var(--space-2);
		overflow: auto;
		padding: var(--space-1) var(--space-3) var(--space-3);
	}
	.none {
		padding: var(--space-6);
		text-align: center;
		color: var(--text-faint);
		font-size: var(--text-sm);
	}
</style>
