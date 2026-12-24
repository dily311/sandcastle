<script lang="ts">
	import type { StoryRecordV1_Serialize as Story } from "$/lib/bindings";
	import { language, t } from "$/i18n/index.svelte";
	import CardGrid from "$/ui/CardGrid.svelte";
	import Icon from "$/ui/Icon.svelte";
	import ListRow from "$/ui/ListRow.svelte";
	import MediaCard from "$/ui/MediaCard.svelte";
	import Menu from "$/ui/Menu.svelte";
	import Thumb from "$/ui/Thumb.svelte";
	import { ago } from "$/ui/time";
	import { href } from "./router.svelte";
	import { lastWords } from "./side/moments";
	import { useApp } from "./state.svelte";
	import { type Asking, storyItems } from "./storyActions";
	import StoryDialogs from "./StoryDialogs.svelte";

	/** Stories as cards or as lines, the same on every page. */
	let { label, stories, look = "cards" }: { label?: string; stories: Story[]; look?: "cards" | "rows" } = $props();
	const app = useApp();
	let asking = $state.raw<Asking | null>(null);
	$effect(() => app.loadPreviews(stories));

	const menuOf = (story: Story) => ({ label: t("stories.menu", { title: story.title }), items: storyItems(app, story, next => (asking = next)) });
	const words = (story: Story) => lastWords(app.preview(story.id)) || t("stories.empty");
	const when = (story: Story) => ago(Number(story.updatedAtMs), language());
	const link = (story: Story) => ({
		href: href({ page: "story", id: story.id }),
		onclick: (e: MouseEvent) => {
			if (e.ctrlKey || e.metaKey || e.shiftKey) return;
			e.preventDefault();
			app.router.go({ page: "story", id: story.id });
		},
	});
</script>

{#snippet branches(count: number)}<Icon name="branch" small /><span class="sr-only">{t("stories.branchCount", { count: String(count) })}</span><span aria-hidden="true">{count}</span>{/snippet}

{#if look === "cards"}
	<CardGrid of="story" {label}>
		{#each stories as story (story.id)}
			{@const count = app.branchesOf(story.id).length}
			<MediaCard title={story.title} detail={words(story)} note={when(story)} menu={menuOf(story)} mark={count ? mark : undefined} {...link(story)}>
				{#snippet picture()}<Thumb name={story.title} sha256={app.coverOf(story)} shape="cover" />{/snippet}
			</MediaCard>
			{#snippet mark()}{@render branches(count)}{/snippet}
		{/each}
	</CardGrid>
{:else}
	<ul aria-label={label}>
		{#each stories as story (story.id)}
			{@const count = app.branchesOf(story.id).length}
			{@const menu = menuOf(story)}
			<li>
				<ListRow size="media" kept title={story.title} detail={words(story)} {...link(story)}>
					{#snippet picture()}<Thumb name={story.title} sha256={app.coverOf(story)} shape="cover" size="var(--row-cover)" />{/snippet}
					{#snippet mark()}{#if count}<span class="count">{@render branches(count)}</span>{/if}<span>{when(story)}</span>{/snippet}
					{#snippet tools()}<Menu icon="dots" {...menu} />{/snippet}
				</ListRow>
			</li>
		{/each}
	</ul>
{/if}
<StoryDialogs bind:asking />

<style>
	ul {
		margin: 0;
		padding: 0;
		list-style: none;
		--row-cover: 5.25rem;
		--thumb-radius: var(--radius-sm);
	}
	.count {
		display: inline-flex;
		align-items: center;
		gap: var(--space-1);
	}
	@media (max-width: 900px) {
		ul {
			--row-cover: 4rem;
		}
	}
</style>
