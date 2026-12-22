<script lang="ts">
	import type { StoryRecordV1_Serialize as Story } from "$/lib/bindings";
	import { t } from "$/i18n/index.svelte";
	import Icon from "$/ui/Icon.svelte";
	import { useApp } from "./state.svelte";
	import DeleteStoryDialog from "./DeleteStoryDialog.svelte";
	import { href, type Route } from "./router.svelte";
	import StoryDialog from "./StoryDialog.svelte";
	import StoryList from "./StoryList.svelte";

	const app = useApp();
	const { router } = app;
	const items = ["home", "stories", "characters", "phone", "library", "world"] as const;
	let renaming = $state.raw<Story | null>(null);
	let deleting = $state.raw<Story | null>(null);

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
	<StoryList
		onopen={(e, story) => follow(e, { page: "story", id: story.id })}
		onrename={story => (renaming = story)}
		ondelete={story => (deleting = story)}
	/>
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
		--side-font: var(--fs-secondary);
		--side-pad: 0.625rem;
		--side-gap: 0.625rem;
	}
	@media (pointer: coarse) {
		aside {
			--row-height: 2rem;
			--side-font: 0.8125rem;
			--side-pad: var(--space-2);
			--side-gap: var(--space-2);
		}
	}
	nav {
		display: flex;
		flex-direction: column;
		gap: 1px;
		padding: var(--space-2) var(--side-gap) 0;
	}
	.item {
		display: flex;
		align-items: center;
		gap: 0.625rem;
		min-height: var(--row-height);
		padding: 0 var(--side-pad);
		border-radius: var(--radius-sm);
		color: var(--text-secondary);
		font-size: var(--side-font);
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
	footer {
		padding: var(--space-2) var(--side-gap) calc(var(--space-2) + var(--safe-bottom));
		background: var(--bg-sunken);
	}
</style>
