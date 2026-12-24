<script lang="ts">
	import { t } from "$/i18n/index.svelte";
	import Badge from "$/ui/Badge.svelte";
	import Icon from "$/ui/Icon.svelte";
	import { useApp } from "./state.svelte";
	import { href, type Route } from "./router.svelte";
	import type { Asking } from "./storyActions";
	import StoryDialogs from "./StoryDialogs.svelte";
	import StoryList from "./StoryList.svelte";

	const app = useApp();
	const { router } = app;
	const items = ["home", "characters", "phone", "library", "settings"] as const;
	let asking = $state.raw<Asking | null>(null);

	function follow(e: MouseEvent, route: Route) {
		if (e.ctrlKey || e.metaKey || e.shiftKey) return;
		e.preventDefault();
		router.go(route);
	}
</script>

{#snippet link(page: (typeof items)[number])}
	<a class="item" href={href({ page })} aria-current={router.route.page === page ? "page" : undefined} onclick={e => follow(e, { page })}>
		<Icon name={page} /><span>{t(`nav.${page}`)}</span>{#if page === "phone"}<Badge value={app.inbox.unread} label={t("phone.unreadAny", { count: String(app.inbox.unread) })} />{/if}
	</a>
{/snippet}

<aside aria-label={t("side.left")}>
	<nav aria-label={t("nav.label")}>
		<button type="button" class="item" title="Ctrl+K" onclick={() => app.search()}><Icon name="search" />{t("search.title")}</button>
		{#each items as page (page)}{@render link(page)}{/each}
	</nav>
	<StoryList onopen={(e, story) => follow(e, { page: "story", id: story.id })} onask={next => (asking = next)} />
</aside>

<StoryDialogs bind:asking />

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
		gap: var(--space-05);
		padding: var(--space-3) var(--space-2) 0;
		--icon-size: var(--icon-size-row);
	}
	.item {
		display: flex;
		flex-shrink: 0;
		align-items: center;
		gap: var(--space-3);
		min-height: var(--row-height);
		padding: 0 var(--space-2);
		border: 0;
		border-radius: var(--radius-sm);
		background: transparent;
		font-size: var(--fs-secondary);
		text-align: left;
		transition: background var(--motion-fast);
	}
	.item:hover {
		background: var(--bg-hover);
	}
	.item[aria-current] {
		background: var(--bg-active);
		font-weight: var(--fw-medium);
	}
	span {
		flex: 1;
	}
</style>
