<script lang="ts">
	import type { StoryRecordV1_Serialize as Story } from "$/lib/bindings";
	import { t } from "$/i18n/index.svelte";
	import Face from "$/ui/Face.svelte";
	import Icon from "$/ui/Icon.svelte";
	import { useApp } from "./state.svelte";
	import DeleteStoryDialog from "./DeleteStoryDialog.svelte";
	import { href, type Route } from "./router.svelte";
	import RenameStoryDialog from "./RenameStoryDialog.svelte";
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

{#snippet link(page: (typeof items)[number])}
	<a class="item" href={href({ page })} aria-current={router.route.page === page ? "page" : undefined} onclick={e => follow(e, { page })}>
		<Icon name={page} />{t(`nav.${page}`)}
	</a>
{/snippet}

<aside aria-label={t("side.left")}>
	<nav aria-label={t("nav.label")}>
		<button type="button" class="item" title="Ctrl+K" onclick={() => app.search()}><Icon name="search" />{t("search.title")}</button>
		{#each items as page (page)}{@render link(page)}{/each}
	</nav>
	<StoryList
		onopen={(e, story) => follow(e, { page: "story", id: story.id })}
		onrename={story => (renaming = story)}
		ondelete={story => (deleting = story)}
	/>
	<footer>
		{#if app.persona}
			<a class="item persona" href={href({ page: "personas" })} aria-current={router.route.page === "personas" ? "page" : undefined} onclick={e => follow(e, { page: "personas" })}>
				<Face person={app.persona} size="1.5rem" /><span>{app.persona.name}</span>
			</a>
		{:else}
			<a class="item persona" href={href({ page: "personas" })} onclick={e => follow(e, { page: "personas" })}><Icon name="characters" />{t("story.persona")}</a>
		{/if}
		<a class="item settings" href={href({ page: "settings" })} aria-label={t("nav.settings")} title={t("nav.settings")} aria-current={router.route.page === "settings" ? "page" : undefined} onclick={e => follow(e, { page: "settings" })}><Icon name="settings" /></a>
	</footer>
</aside>

{#if renaming}<RenameStoryDialog story={renaming} onclose={() => (renaming = null)} />{/if}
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
	button.item {
		border: 0;
		background: transparent;
		text-align: left;
	}
	button.item:hover {
		background: var(--bg-hover);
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
	.persona {
		flex: 1;
		min-width: 0;
		min-height: 2.25rem;
	}
	.persona span {
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
	}
	.settings {
		justify-content: center;
		width: 2.25rem;
		padding: 0;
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
		display: flex;
		gap: var(--space-1);
		padding: var(--space-2) var(--side-gap) calc(var(--space-2) + var(--safe-bottom));
		background: var(--bg-sunken);
	}
</style>
