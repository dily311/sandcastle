<script lang="ts">
	import { t } from "$/i18n/index.svelte";
	import Icon from "$/ui/Icon.svelte";
	import IconButton from "$/ui/IconButton.svelte";
	import ArtSlot from "./ArtSlot.svelte";
	import { href, type Route } from "./router.svelte";
	import { useApp } from "./state.svelte";
	import { createToday } from "./today.svelte";

	/** Only the menu. The room below it belongs to the drawing of the theme. */
	let { onclose }: { onclose: () => void } = $props();
	const app = useApp();
	const { router } = app;
	const today = createToday(app, () => app.dailyOf(app.phoneHolder?.id));
	const items = [
		{ page: "home", icon: "home" },
		{ page: "characters", icon: "characters" },
		{ page: "personas", icon: "person" },
		{ page: "world", icon: "world" },
		{ page: "stories", icon: "stories" },
		{ page: "phone", icon: "phone" },
		{ page: "library", icon: "library" },
		{ page: "settings", icon: "settings" },
	] as const;
	const current = $derived(router.route.page === "story" ? "stories" : router.route.page);

	function follow(e: MouseEvent, route: Route) {
		if (e.ctrlKey || e.metaKey || e.shiftKey) return;
		e.preventDefault();
		router.go(route);
	}
</script>

<aside aria-label={t("side.left")} data-region="nav">
	<ArtSlot slot="nav" />
	<div class="crown" data-tauri-drag-region>
		<button type="button" class="search sc-press" title="Ctrl+K" onclick={() => app.search()}><Icon name="search" /><span>{t("search.title")}</span></button>
		<IconButton icon="left" label={t("side.leftClose")} aria-expanded="true" onclick={onclose} />
	</div>
	<nav aria-label={t("nav.label")}>
		{#each items as { page, icon } (page)}
			<a class="sc-press sc-press-inset" href={href({ page })} aria-current={current === page ? "page" : undefined} onclick={e => follow(e, { page })}><Icon name={icon} />{t(`nav.${page}`)}{#if page === "phone" && today.unread}<small class="unread" aria-label={t("phone.unread", { count: String(today.unread) })}>{today.unread}</small>{/if}</a>
		{/each}
	</nav>
</aside>

<style>
	aside {
		position: relative;
		display: flex;
		flex-direction: column;
		height: 100%;
		padding-top: var(--safe-top);
		padding-bottom: var(--safe-bottom);
		padding-left: var(--safe-left);
	}
	.crown {
		position: relative;
		z-index: var(--layer-content);
		display: flex;
		flex: none;
		align-items: center;
		gap: var(--space-4);
		height: var(--height-bar);
		padding: 0 var(--space-10);
	}
	/* The button is not a chosen thing while the sidebar is open. */
	.crown > :global(button[aria-expanded]) {
		background-color: transparent;
		color: var(--color-text-soft);
	}
	.search {
		--press-rest: var(--color-input);
		--press-ink: var(--color-text-soft);
		display: flex;
		flex: 1;
		align-items: center;
		gap: var(--space-10);
		min-width: 0;
		height: var(--height-control);
		padding: 0 var(--space-10);
		border-radius: var(--radius-control);
		white-space: nowrap;
	}
	nav {
		position: relative;
		z-index: var(--layer-content);
		flex: 1;
		min-height: 0;
		padding: 0 var(--space-10) var(--space-12);
		overflow-y: auto;
	}
	a {
		display: flex;
		align-items: center;
		gap: var(--space-10);
		min-height: var(--height-row);
		padding: 0 var(--space-10);
		border-radius: var(--radius-control);
	}
	.unread {
		display: grid;
		place-items: center;
		min-width: var(--size-avatar-small);
		height: var(--size-avatar-small);
		margin-right: calc(-1 * var(--space-6));
		margin-left: auto;
		padding: 0 var(--space-6);
		border-radius: var(--radius-round);
		background-color: var(--color-accent);
		color: var(--color-on-accent);
		font: var(--text-caption-strong);
	}
	a[aria-current] {
		font: var(--text-body-medium);
	}
</style>
