<script lang="ts">
	import type { Snippet } from "svelte";
	import { t } from "$/i18n/index.svelte";
	import HomePage from "$/pages/HomePage.svelte";
	import SettingsPage from "$/pages/SettingsPage.svelte";
	import SoonPage from "$/pages/SoonPage.svelte";
	import StoriesPage from "$/pages/StoriesPage.svelte";
	import StoryPage from "$/pages/StoryPage.svelte";
	import { useApp } from "./state.svelte";
	import LeftSidebar from "./LeftSidebar.svelte";
	import { limits } from "./layout.svelte";
	import RightSidebar from "./RightSidebar.svelte";
	import type { Side } from "./router.svelte";
	import TopBar from "./TopBar.svelte";

	let { degraded }: { degraded: boolean } = $props();
	const app = useApp();
	const { router, layout } = app;
	const route = $derived(router.route);
	const story = $derived(route.page === "story" ? app.story(route.id) : undefined);
	const shown = (side: Side) => (layout.narrow ? router.drawer === side : layout.open[side]);
	const toggle = (side: Side) => {
		if (!layout.narrow) layout.toggle(side);
		else if (router.drawer === side) router.closeDrawer();
		else router.openDrawer(side);
	};

	function drag(side: Side, start: PointerEvent) {
		const handle = start.currentTarget as HTMLElement;
		const from = layout.width[side];
		handle.setPointerCapture(start.pointerId);
		const move = (e: PointerEvent) => layout.resize(side, from + (e.clientX - start.clientX) * (side === "left" ? 1 : -1));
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
	const focusInside = (drawer: HTMLElement) => {
		if (!layout.narrow) return;
		const before = document.activeElement as HTMLElement | null;
		drawer.focus();
		return () => before?.focus();
	};
</script>

<svelte:window onkeydown={e => e.key === "Escape" && router.drawer && router.closeDrawer()} />

{#snippet column(side: Side, content: Snippet)}
	{#if layout.narrow}
		<button class="overlay" type="button" tabindex="-1" aria-label={t("side.close")} onclick={() => router.closeDrawer()}></button>
	{/if}
	<div class="column {side}" class:drawer={layout.narrow} tabindex="-1" style:width={layout.narrow ? null : `${layout.width[side]}px`} {@attach focusInside}>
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
{#snippet left()}<LeftSidebar />{/snippet}
{#snippet right()}{#if story}<RightSidebar {story} />{/if}{/snippet}

<div class="shell">
	{#if shown("left")}{@render column("left", left)}{/if}
	<main inert={layout.narrow && router.drawer !== null}>
		<TopBar {story} leftOpen={shown("left")} rightOpen={shown("right")} {toggle} />
		{#if degraded}<p class="band" role="status">{t("start.degraded")}</p>{/if}
		<div class="page">
			{#if route.page === "story"}
				<StoryPage {story} />
			{:else if route.page === "settings"}
				<SettingsPage />
			{:else if route.page === "stories"}
				<StoriesPage />
			{:else if route.page === "home"}
				<HomePage />
			{:else}
				<SoonPage />
			{/if}
		</div>
	</main>
	{#if story && shown("right")}{@render column("right", right)}{/if}
</div>

<style>
	.shell {
		position: relative;
		display: flex;
		height: 100%;
		overflow: hidden;
	}
	main {
		display: flex;
		flex: 1;
		flex-direction: column;
		min-width: 0;
		background: var(--bg-main);
	}
	.page {
		display: flex;
		flex: 1;
		flex-direction: column;
		min-height: 0;
		padding-right: var(--safe-right);
		padding-bottom: var(--safe-bottom);
		padding-left: var(--safe-left);
		overflow-y: auto;
	}
	.band {
		padding: var(--space-2) var(--space-4);
		background: var(--accent-soft);
		font-size: var(--fs-secondary);
	}
	.column {
		position: relative;
		flex-shrink: 0;
		background: var(--bg-sidebar);
	}
	.column:focus {
		outline: 0;
	}
	.drawer {
		position: absolute;
		z-index: 10;
		top: 0;
		bottom: 0;
		width: min(86%, 340px);
	}
	.drawer.left {
		left: 0;
	}
	.drawer.right {
		right: 0;
	}
	.overlay {
		position: absolute;
		z-index: 9;
		inset: 0;
		border: 0;
		background: var(--overlay);
	}
	.grip {
		position: absolute;
		z-index: 1;
		top: 0;
		bottom: 0;
		width: 6px;
		cursor: col-resize;
		touch-action: none;
	}
	.left .grip {
		right: 0;
	}
	.right .grip {
		left: 0;
	}
	.grip:hover,
	.grip:focus-visible {
		background: var(--bg-hover);
	}
</style>
