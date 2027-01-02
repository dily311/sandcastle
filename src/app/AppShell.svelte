<script lang="ts">
	import { refuse } from "$/app/drop";
	import { untrack, type Snippet } from "svelte";
	import { t } from "$/i18n/index.svelte";
	import HomePage from "$/pages/HomePage.svelte";
	import { useApp } from "./state.svelte";
	import { wearForStory } from "./appearance.svelte";
	import { createDrawers } from "./drawer.svelte";
	import LeftSidebar from "./LeftSidebar.svelte";
	import MusicMiniPlayer from "./MusicMiniPlayer.svelte";
	import MusicStatus from "./MusicStatus.svelte";
	import TaskStatus from "./TaskStatus.svelte";
	import { type Action, pressed } from "./keys.svelte";
	import { limits, textScale } from "./layout.svelte";
	import { themeIdOf } from "./people";
	import RemoteBanner from "./RemoteBanner.svelte";
	import type { Side } from "./router.svelte";
	import TopBar from "./TopBar.svelte";
	import YouTubeDock from "./YouTubeDock.svelte";
	import Lazy from "./LazyPart.svelte";
	import { lazy } from "./lazyLoad.svelte";

	/** Pages and what opens over them come in files of their own, fetched the first time they are shown. */
	const parts = {
		settings: lazy(() => import("$/pages/settings/SettingsDialog.svelte")),
		people: lazy(() => import("$/pages/PeoplePage.svelte")),
		library: lazy(() => import("$/pages/library/LibraryPage.svelte")),
		phone: lazy(() => import("$/pages/PhonePage.svelte")),
		stories: lazy(() => import("$/pages/StoriesPage.svelte")),
		story: lazy(() => import("$/pages/story/StoryPage.svelte")),
		right: lazy(() => import("./RightSidebar.svelte")),
		search: lazy(() => import("./SearchDialog.svelte")),
		newStory: lazy(() => import("./NewStoryDialog.svelte")),
		importing: lazy(() => import("./ImportDialog.svelte")),
		epub: lazy(() => import("./side/EpubExportDialog.svelte")),
	};

	let { degraded, onDisconnect }: { degraded: boolean; onDisconnect?: () => Promise<void> | void } = $props();
	const app = useApp();
	const { router, layout } = app;
	const route = $derived(router.page);
	const story = $derived(route.page === "story" ? app.story(route.id) : undefined);
	const readingId = $derived(story?.id);
	const readingPersona = $derived(story?.personaId);
	$effect(() => {
		const id = readingId;
		void readingPersona;
		if (id) untrack(() => app.recordViewed(id));
	});
	const drawers = createDrawers(
		router,
		() => layout.narrow,
		side => side === "left" || story !== undefined,
	);
	$effect(() => {
		if (story) app.visit(story.id);
		app.collection.syncStory(story?.id ?? null);
	});
	$effect(() => {
		if (app.assistant.open && app.assistant.storyId !== story?.id) app.assistant.clear();
	});
	$effect(() => {
		if (app.assistant.sending && app.assistant.activeTaskId) void app.assistant.checkTaskCompletion();
	});
	/** While the theme of the app is being chosen, that one is worn. */
	const theme = $derived(story && !app.notify?.disguiseMode && router.settings?.tab !== "theme" ? themeIdOf(story) : null);
	$effect(() => {
		wearForStory(theme);
		return () => wearForStory(null);
	});
	const shown = (side: Side) => (layout.narrow ? drawers.side === side : layout.open[side]);
	const expanded = (side: Side) => (layout.narrow ? router.drawer === side : layout.open[side]);
	const slide = (side: Side) => `translateX(${(drawers.position - 1) * (side === "left" ? 100 : -100)}%)`;
	const toggle = (side: Side) => {
		if (!layout.narrow) layout.toggle(side);
		else if (router.drawer === side) router.closeDrawer();
		else router.openDrawer(side);
	};

	function drag(side: Side, start: PointerEvent) {
		const handle = start.currentTarget as HTMLElement;
		const from = layout.width[side];
		const scale = textScale();
		handle.setPointerCapture(start.pointerId);
		const move = (e: PointerEvent) => layout.resize(side, from + ((e.clientX - start.clientX) / scale) * (side === "left" ? 1 : -1));
		const stop = () => handle.removeEventListener("pointermove", move);
		handle.addEventListener("pointermove", move);
		handle.addEventListener("lostpointercapture", stop, { once: true });
	}
	function nudge(side: Side, e: KeyboardEvent) {
		const step = { ArrowLeft: -16, ArrowRight: 16 }[e.key];
		if (!step) return;
		e.preventDefault();
		layout.resize(side, layout.width[side] + (side === "left" ? step : -step));
	}
	/** What the keys do. The settings and other windows over the page are left as they are. */
	const over = () => document.querySelector("dialog[open]") !== null;
	const run: Record<Action, () => void> = {
		search: () => app.search(story?.id),
		newStory: () => over() || app.newStory(),
		settings: () => router.settings || router.go({ page: "settings", tab: layout.narrow ? undefined : router.lastSettings }),
		home: () => over() || router.go({ page: "home" }),
		back: () => history.back(),
		forward: () => history.forward(),
		left: () => over() || toggle("left"),
		right: () => over() || (story && toggle("right")),
		play: () => app.music.toggleManual(),
		previousTrack: () => void app.music.previousManual(),
		nextTrack: () => void app.music.nextManual(),
	};
	const focusInside = (drawer: HTMLElement) => {
		// Not while a finger is still pulling it out.
		if (!layout.narrow || !router.drawer) return;
		const before = document.activeElement as HTMLElement | null;
		drawer.focus();
		return () => before?.focus({ preventScroll: true });
	};
</script>

<svelte:window
	ondragover={refuse}
	ondrop={refuse}
	onkeydown={e => {
		if (e.key === "Escape" && router.drawer) router.closeDrawer();
		const now = pressed(e);
		const action = now && !e.defaultPrevented && app.keys.at(now);
		if (!action) return;
		e.preventDefault();
		run[action]();
	}}
/>

{#snippet column(side: Side, content: Snippet)}
	{#if layout.narrow}
		<button class="overlay" type="button" tabindex="-1" aria-label={t("side.close")} style:opacity={drawers.position} onclick={() => router.closeDrawer()}></button>
	{/if}
	<div class="column {side}" class:drawer={layout.narrow} tabindex="-1" style:width={layout.narrow ? null : `${layout.width[side] / 16}rem`} style:transform={layout.narrow ? slide(side) : null} {@attach focusInside}>
		{@render content()}
		{#if !layout.narrow}
			<!-- svelte-ignore a11y_no_noninteractive_tabindex, a11y_no_noninteractive_element_interactions -->
			<div
				class="grip"
				role="separator"
				tabindex="0"
				aria-orientation="vertical"
				aria-label={t(side === "left" ? "side.leftWidth" : "side.rightWidth")}
				aria-valuenow={layout.width[side]}
				aria-valuemin={limits[side].min}
				aria-valuemax={limits[side].max}
				onpointerdown={e => drag(side, e)}
				onkeydown={e => nudge(side, e)}
				ondblclick={() => layout.resize(side, limits[side].normal)}
			></div>
		{/if}
	</div>
{/snippet}
{#if router.settings}<Lazy of={parts.settings} props={{ route: router.settings }} dialog />{/if}
{#if app.searching !== null}<Lazy of={parts.search} props={{ storyId: app.searching || null, onclose: app.endSearch }} dialog />{/if}
{#if app.imports.asked || app.imports.now || app.imports.report}<Lazy of={parts.importing} props={{}} dialog />{/if}
{#if app.creating}<Lazy of={parts.newStory} props={{ onclose: app.endNewStory }} dialog />{/if}
{#if app.collection.dialogOpen}<Lazy of={parts.epub} props={{}} dialog />{/if}
<YouTubeDock />

{#snippet left()}<LeftSidebar onclose={() => toggle("left")} />{/snippet}
{#snippet right()}{#if story}<Lazy of={parts.right} props={{ story }} />{/if}{/snippet}

<!-- svelte-ignore a11y_no_static_element_interactions -->
<div class="shell" data-region="app" ontouchstart={drawers.ontouchstart} ontouchmove={drawers.ontouchmove} ontouchend={drawers.ontouchend} ontouchcancel={drawers.ontouchcancel}>
	{#if shown("left")}{@render column("left", left)}{/if}
	<main inert={layout.narrow && router.drawer !== null}>
		<TopBar {story} leftOpen={expanded("left")} rightOpen={expanded("right")} last={layout.narrow || !story || !layout.open.right} {toggle} />
		<RemoteBanner {onDisconnect} />
		{#if degraded}<p class="band" role="status">{t("start.degraded")}</p>{/if}
		<div class="page" class:whole={route.page === "story" || route.page === "phone"} data-scroll data-region="main" data-face={route.page === "library" || route.page === "world" ? "grouped" : undefined}>
			{#if route.page === "story"}
				<Lazy of={parts.story} props={{ story }} />
			{:else if route.page === "stories"}
				<Lazy of={parts.stories} props={{}} />
			{:else if route.page === "characters" || route.page === "personas"}
				<Lazy of={parts.people} props={{ page: route.page, id: route.id, edit: route.edit }} />
			{:else if route.page === "library" || route.page === "world"}
				{#key route.page}<Lazy of={parts.library} props={{ page: route.page, id: route.id }} />{/key}
			{:else if route.page === "phone"}
				<Lazy of={parts.phone} props={{}} />
			{:else}
				<HomePage />
			{/if}
		</div>
		{#if !layout.narrow}
			{#if !story || !layout.open.right}<MusicStatus clear={route.page === "story"} />{/if}
		{:else if route.page !== "story" && !app.notify?.disguiseMode && (app.music.manualCurrent !== null || app.music.manualQueue.length > 0 || app.music.manualStatusKind !== "idle")}
			<div class="music-bar"><MusicMiniPlayer /></div>
		{/if}
		<TaskStatus />
	</main>
	{#if story && shown("right")}{@render column("right", right)}{/if}
</div>

<style>
	.shell {
		position: relative;
		display: flex;
		height: calc(100% - var(--keyboard));
		overflow: hidden;
	}
	main {
		position: relative;
		display: flex;
		flex: 1;
		flex-direction: column;
		min-width: 0;
		background-color: var(--color-main);
	}
	.page {
		position: relative;
		z-index: var(--layer-art);
		display: flex;
		flex: 1;
		flex-direction: column;
		min-height: 0;
		padding-right: var(--safe-right);
		padding-bottom: var(--safe-bottom);
		padding-left: var(--safe-left);
		overflow-y: auto;
		/* What is on the page does not move when it grows longer than the window. */
		scrollbar-gutter: stable;
		scrollbar-width: thin;
		scrollbar-color: var(--color-line-strong) transparent;
	}
	/* These scroll by themselves inside, and take all of the width. */
	.whole {
		overflow: hidden;
		scrollbar-gutter: auto;
	}
	/* The home screen of the phone reaches the top of the window, behind the buttons. */
	main:has(:global([data-cover])) > :global(header) {
		position: absolute;
		inset: 0 0 auto;
		pointer-events: none;
	}
	main:has(:global([data-cover])) > :global(header > button) {
		pointer-events: auto;
	}
	/* The end of the page can be scrolled out from under the name of the song. */
	.page:not(.whole):has(~ :global(.status)) {
		padding-bottom: calc(var(--height-control-small) + var(--space-12));
	}
	/* A running task reserves a compact row; the desktop player stays above it. */
	main:has(> :global(.task-bar)) {
		--task-status-height: calc(var(--height-control-small) + var(--safe-bottom) + var(--stroke-thin));
	}
	main:has(> :global(.task-bar)) > .music-bar {
		padding-bottom: var(--space-12);
	}
	.music-bar {
		position: relative;
		z-index: var(--layer-content);
		flex-shrink: 0;
		padding: 0 var(--safe-right) calc(var(--space-12) + var(--safe-bottom)) var(--safe-left);
	}
	main:has(> .music-bar) > .page {
		padding-bottom: 0;
	}
	.band {
		padding: var(--space-8) var(--space-16);
		background-color: var(--color-accent-soft);
	}
	.column {
		position: relative;
		flex-shrink: 0;
	}
	/* One line parts the sidebar from the page. */
	.column.left {
		border-right: var(--stroke-thin) solid var(--color-line-strong);
	}
	.column:focus {
		outline: 0;
	}
	.drawer {
		position: absolute;
		z-index: var(--layer-drawer);
		top: 0;
		bottom: 0;
		width: min(100% - var(--space-48), var(--width-nav));
	}
	.drawer.left {
		left: 0;
	}
	.drawer.right {
		right: 0;
		width: 100%;
	}
	.overlay {
		position: absolute;
		z-index: var(--layer-bar);
		inset: 0;
		background-color: var(--color-scrim);
	}
	.grip {
		position: absolute;
		z-index: var(--layer-bar);
		top: 0;
		bottom: 0;
		width: var(--space-6);
		cursor: col-resize;
		touch-action: none;
	}
	.left .grip {
		right: 0;
	}
	.right .grip {
		left: 0;
	}
	/* Only the line itself changes its color, as thin as before. */
	.grip::after {
		position: absolute;
		top: 0;
		bottom: 0;
		width: var(--stroke-thin);
		content: "";
	}
	.left .grip::after {
		right: calc(-1 * var(--stroke-thin));
	}
	.right .grip::after {
		left: 0;
	}
	.grip:focus-visible {
		outline: 0;
	}
	.grip:is(:hover, :active, :focus-visible)::after {
		background-color: var(--color-accent);
	}
</style>
