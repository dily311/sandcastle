<script lang="ts">
	import type { StoryRecordV1_Serialize as Story } from "$/lib/bindings";
	import { t, type TextKey } from "$/i18n/index.svelte";
	import IconButton from "$/ui/IconButton.svelte";
	import Menu from "$/ui/Menu.svelte";
	import { templates } from "./game.svelte";
	import { isDaily } from "./people";
	import NavButtons from "./NavButtons.svelte";
	import StatusButton from "./StatusButton.svelte";
	import { useApp } from "./state.svelte";
	import LazyPart from "./LazyPart.svelte";
	import { lazy } from "./lazyLoad.svelte";
	import { parentOf, type Side } from "./router.svelte";

	interface Props {
		story: Story | undefined;
		leftOpen: boolean;
		rightOpen: boolean;
		/** Nothing stands to the right of it, so the window buttons lie over its end. */
		last: boolean;
		toggle: (side: Side) => void;
	}
	const settings = lazy(() => import("$/pages/game/GameSettings.svelte"));
	let setting = $state(false);
	let { story, leftOpen, rightOpen, last, toggle }: Props = $props();
	const app = useApp();
	const { router, layout } = app;
	const title = $derived.by(() => {
		const { page } = router.route;
		if (page === "story") return story?.title ?? "";
		if (router.route.page === "settings" && router.route.tab) return t(`settings.${router.route.tab}`);
		return t(`nav.${page}` satisfies TextKey);
	});
	/** The list this page came from, for the pages a phone shows one at a time. */
	const above = $derived(parentOf(router.route));
	const inside = $derived(layout.narrow && above !== null);
</script>

<header class:last class:over={story} data-region="header" data-tauri-drag-region>
	{#if inside}
		<IconButton icon="back" label={t("nav.back")} onclick={() => router.up(above!)} />
	{:else if !leftOpen}
		<NavButtons open={false} toggle={() => toggle("left")} />
	{/if}
	<!-- Hidden where the chapter, the sidebar, or the settings section already shows the name. -->
	<h1 data-tauri-drag-region><span data-tauri-drag-region class:sr-only={story || !layout.narrow || inside}>{title}</span></h1>
	{#if story}
		{#if app.playable && !isDaily(story) && !app.agents.has(story.id)}
			{@const plays = app.plays(story.id)}
			{#if plays}<Menu icon="grid" label={t("game.template")} items={[...templates.map(name => ({ label: t(`game.${name}`), checked: app.game.templateOf(story.id) === name, run: () => app.game.pick(story.id, name) })), { label: t("game.settings"), icon: "settings", separated: true, run: () => void (setting = true) }]} />{/if}
			<IconButton icon={plays ? "stories" : "game"} label={t(plays ? "game.toStory" : "game.toGame")} onclick={() => app.game.show(story.id, plays ? "story" : "game")} />
		{/if}
		{#if app.settings?.statusPlace === "top"}<StatusButton {story} />{/if}
		<IconButton icon="right" label={t(rightOpen ? "side.rightClose" : "side.rightOpen")} aria-expanded={rightOpen} onclick={() => toggle("right")} />
	{/if}
</header>
{#if setting && story}<LazyPart of={settings} props={{ story, onclose: () => void (setting = false) }} dialog />{/if}

<style>
	header {
		position: relative;
		z-index: var(--layer-content);
		display: flex;
		flex-shrink: 0;
		align-items: center;
		height: calc(var(--height-bar) + var(--safe-top));
		padding: var(--safe-top) calc(var(--space-10) + var(--safe-right)) 0 calc(var(--space-10) + var(--safe-left));
	}
	/* Over the text of a story only the buttons show, and the text between them can be picked. */
	.over {
		position: absolute;
		inset: 0 0 auto;
		pointer-events: none;
	}
	.over {
		transition:
			translate var(--motion-panel) var(--ease-out),
			visibility 0s;
	}
	:global(:root[data-quiet]) .over {
		visibility: hidden;
		translate: 0 -100%;
		transition-delay: 0s, var(--motion-panel);
	}
	/* Over a picture the buttons have a ground of their own. */
	:global(main:has([data-staged])) .over > :global(button) {
		background-color: var(--color-main);
	}
	.over > :global(button) {
		pointer-events: auto;
	}
	.last {
		padding-right: calc(var(--space-10) + var(--safe-right) + var(--window-buttons));
	}
	h1 {
		flex: 1;
		min-width: 0;
		padding: 0 var(--space-4);
		overflow: hidden;
		font: var(--text-section);
		text-overflow: ellipsis;
		white-space: nowrap;
	}
	header > :global(button[aria-expanded="true"]) {
		background-color: transparent;
		color: var(--color-text-soft);
	}
</style>
