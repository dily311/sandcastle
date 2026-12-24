<script lang="ts">
	import type { StoryRecordV1_Serialize as Story } from "$/lib/bindings";
	import { t } from "$/i18n/index.svelte";
	import FilterMenu from "$/ui/FilterMenu.svelte";
	import Fold from "$/ui/Fold.svelte";
	import IconButton from "$/ui/IconButton.svelte";
	import SearchField from "$/ui/SearchField.svelte";
	import { createStoryView } from "./listing.svelte";
	import { isPinned } from "./people";
	import { useApp } from "./state.svelte";
	import type { Asking } from "./storyActions";
	import StoryListItem from "./StoryListItem.svelte";

	let { onopen, onask }: { onopen: (e: MouseEvent, story: Story) => void; onask: (asking: Asking) => void } = $props();
	const app = useApp();
	/** Hundreds of stories come in as they are scrolled to. */
	const PAGE = 60;
	let most = $state(PAGE);
	let searching = $state(false);
	let query = $state("");
	const view = createStoryView(app, "sandcastle.storyList", () => (searching ? query : ""));
	const pinned = $derived(view.found.filter(isPinned));
	const rest = $derived(view.found.filter(s => !isPinned(s)));
	const groups = $derived(view.grouped(rest));
	$effect(() => {
		if (searching) app.loadPreviews(app.stories);
	});
</script>

{#snippet rows(stories: Story[])}
	<ul>{#each stories.slice(0, most) as story (story.id)}<StoryListItem {story} {onask} onopen={e => onopen(e, story)} />{/each}</ul>
{/snippet}

<div
	class="scroll"
	onscroll={e => {
		const { scrollHeight, scrollTop, clientHeight } = e.currentTarget;
		if (most < view.found.length && scrollHeight - scrollTop - clientHeight < clientHeight) most += PAGE;
	}}
>
	{#if pinned.length}
		<section aria-label={t("stories.pinned")}><Fold title={t("stories.pinned")} open={view.isOpen("pinned")} onturn={() => view.turn("pinned")}>{@render rows(pinned)}</Fold></section>
	{/if}
	<section aria-label={t("stories.recent")}>
		<Fold title={view.character?.name ?? t("stories.recent")} open={view.isOpen("recent")} sticky onturn={() => view.turn("recent")}>
			{#snippet tools()}
				<IconButton icon="search" look="small" label={t("stories.search")} aria-pressed={searching} onclick={() => (searching = !searching)} />
				<FilterMenu look="small" label={t("stories.filter")} settings={view.settings} onreset={view.onreset} />
				<IconButton icon="plus" look="small" label={t("stories.new")} onclick={() => app.newStory()} />
			{/snippet}
			<!-- svelte-ignore a11y_autofocus -->
			{#if searching}<div class="search"><SearchField autofocus label={t("stories.search")} bind:value={query} /></div>{/if}
			{#each groups as group (group.id)}
				<Fold title={group.name} count={group.stories.length} open={view.isOpen(`in:${group.id}`)} onturn={() => view.turn(`in:${group.id}`)}>{@render rows(group.stories)}</Fold>
			{:else}
				{@render rows(rest)}
				{#if app.loaded && !view.found.length}<p>{t(app.stories.length ? "stories.noMatch" : "stories.none")}</p>{/if}
			{/each}
		</Fold>
	</section>
</div>

<style>
	.scroll {
		display: flex;
		flex: 1;
		flex-direction: column;
		gap: var(--space-3);
		min-height: 0;
		padding: var(--space-4) var(--space-2) calc(var(--space-2) + var(--safe-bottom));
		overflow-y: auto;
	}
	.search {
		display: flex;
		padding: var(--space-1) 0;
	}
	ul {
		margin: 0;
		padding: 0;
		list-style: none;
	}
	p {
		padding: var(--space-2);
		color: var(--text-secondary);
		font-size: var(--fs-caption);
	}
</style>
