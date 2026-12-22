<script lang="ts">
	import type { StoryRecordV1_Serialize as Story } from "$/lib/bindings";
	import { t } from "$/i18n/index.svelte";
	import Icon from "$/ui/Icon.svelte";
	import IconButton from "$/ui/IconButton.svelte";
	import { useApp } from "./state.svelte";
	import DeleteStoryDialog from "./DeleteStoryDialog.svelte";
	import { href, type Route } from "./router.svelte";
	import StoryDialog from "./StoryDialog.svelte";
	import StoryListItem from "./StoryListItem.svelte";

	const app = useApp();
	const { router } = app;
	const items = ["home", "stories", "characters", "phone", "library", "world"] as const;
	let query = $state("");
	let renaming = $state.raw<Story | null>(null);
	let deleting = $state.raw<Story | null>(null);
	const found = $derived(app.stories.filter(s => s.title.toLocaleLowerCase().includes(query.trim().toLocaleLowerCase())));

	function follow(e: MouseEvent, route: Route) {
		if (e.ctrlKey || e.metaKey || e.shiftKey) return;
		e.preventDefault();
		router.go(route);
	}
</script>

{#snippet link(page: (typeof items)[number] | "settings")}
	<a class="item" href={href({ page })} aria-current={router.route.page === page ? "page" : undefined} onclick={e => follow(e, { page })}>
		<Icon name={page} />{t(`nav.${page}`)}
	</a>
{/snippet}

<aside aria-label={t("side.left")}>
	<nav aria-label={t("nav.label")}>
		{#each items as page (page)}{@render link(page)}{/each}
	</nav>
	<section aria-labelledby="recent-stories">
		<div class="head">
			<h2 id="recent-stories">{t("stories.recent")}</h2>
			<IconButton icon="plus" label={t("stories.new")} onclick={app.newStory} />
		</div>
		<label class="search">
			<Icon name="search" /><span class="sr-only">{t("stories.search")}</span>
			<input type="search" placeholder={t("stories.search")} bind:value={query} />
		</label>
		<ul>
			{#each found as story (story.id)}
				<StoryListItem {story} onopen={e => follow(e, { page: "story", id: story.id })} onrename={() => (renaming = story)} ondelete={() => (deleting = story)} />
			{:else}
				{#if app.loaded}<li class="none">{t(query.trim() ? "stories.noMatch" : "stories.none")}</li>{/if}
			{/each}
		</ul>
	</section>
	<footer>{@render link("settings")}</footer>
</aside>

{#if renaming}<StoryDialog story={renaming} onclose={() => (renaming = null)} />{/if}
{#if deleting}<DeleteStoryDialog story={deleting} onclose={() => (deleting = null)} />{/if}

<style>
	aside {
		display: flex;
		flex-direction: column;
		height: 100%;
		padding-top: var(--safe-top);
		padding-left: var(--safe-left);
	}
	nav {
		display: flex;
		flex-direction: column;
		gap: 1px;
		padding: var(--space-3) 0.625rem var(--space-1);
	}
	.item {
		display: flex;
		align-items: center;
		gap: 0.625rem;
		min-height: var(--row-height);
		padding: 0 0.625rem;
		border-radius: var(--radius-sm);
		color: var(--text-secondary);
		font-size: var(--fs-secondary);
		font-weight: var(--fw-medium);
	}
	.item > :global(svg) {
		width: 1rem;
		height: 1rem;
	}
	.item:hover {
		background: var(--bg-hover);
		color: var(--text-primary);
	}
	.item[aria-current] {
		background: var(--bg-active);
		color: var(--text-primary);
	}
	section {
		display: flex;
		flex: 1;
		flex-direction: column;
		gap: var(--space-2);
		min-height: 0;
		padding: var(--space-2) 0.625rem 0;
	}
	.head {
		display: flex;
		align-items: center;
		justify-content: space-between;
	}
	.head > :global(button) {
		height: var(--row-height);
	}
	h2 {
		padding: 0 0.625rem;
		font-size: var(--fs-body);
		font-weight: var(--fw-heavy);
	}
	.search {
		display: flex;
		flex-shrink: 0;
		align-items: center;
		gap: var(--space-2);
		height: var(--row-height);
		padding: 0 0.625rem;
		border-radius: var(--radius-sm);
		background: var(--bg-sunken);
		color: var(--text-secondary);
		font-size: var(--fs-secondary);
	}
	.search > :global(svg) {
		width: 1rem;
		height: 1rem;
	}
	.search:focus-within {
		outline: 2px solid var(--focus-ring);
	}
	input {
		flex: 1;
		min-width: 0;
		border: 0;
		outline: 0;
		background: transparent;
		color: var(--text-primary);
	}
	ul {
		flex: 1;
		margin: 0;
		padding: 0 0 var(--space-2);
		overflow-y: auto;
		list-style: none;
	}
	.none {
		padding: var(--space-2) 0.625rem;
		color: var(--text-secondary);
		font-size: var(--fs-secondary);
	}
	footer {
		padding: 0.625rem 0.625rem calc(0.625rem + var(--safe-bottom));
		background: var(--bg-sunken);
	}
</style>
