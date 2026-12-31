<script lang="ts">
	import { tick } from "svelte";
	import type { StoryRecordV1_Serialize as Story } from "$/lib/bindings";
	import { t } from "$/i18n/index.svelte";
	import Icon from "$/ui/Icon.svelte";
	import IconButton from "$/ui/IconButton.svelte";
	import { createSorting, moved } from "$/ui/sorting.svelte";
	import MusicStatus from "./MusicStatus.svelte";
	import Appearance from "./side/Appearance.svelte";
	import Bgm from "./side/Bgm.svelte";
	import Cast from "./side/Cast.svelte";
	import Chapters from "./side/Chapters.svelte";
	import Context from "./side/Context.svelte";
	import Memories from "./side/Memories.svelte";
	import Overview from "./side/Overview.svelte";
	import Phone from "./side/Phone.svelte";
	import Pictures from "./side/Pictures.svelte";
	import Status from "./side/Status.svelte";
	import StoryScripts from "./side/StoryScripts.svelte";
	import { useApp } from "./state.svelte";

	let { story }: { story: Story } = $props();
	const app = useApp();
	const { layout, router } = app;
	const all = [
		{ id: "overview", icon: "manage", view: null },
		{ id: "context", icon: "gauge", view: Context },
		{ id: "chapters", icon: "tree", view: Chapters },
		{ id: "memory", icon: "database", view: Memories },
		{ id: "pictures", icon: "image", view: Pictures },
		{ id: "cast", icon: "cast", view: Cast },
		{ id: "status", icon: "variable", view: Status },
		{ id: "phone", icon: "phone", view: Phone },
		{ id: "appearance", icon: "theme", view: Appearance },
		{ id: "scripts", icon: "code", view: StoryScripts },
		{ id: "bgm", icon: "music", view: Bgm },
	] as const;
	type Tab = (typeof all)[number]["id"];
	const tab = $derived<Tab>(all.find(one => one.id === app.panel)?.id ?? "overview");
	const place = (one: Tab) => {
		const at = layout.tabs.indexOf(one);
		return at < 0 ? layout.tabs.length : at;
	};
	const saved = $derived(all.toSorted((a, b) => place(a.id) - place(b.id)));
	/** The order while an icon is dragged. */
	let moving = $state.raw<typeof saved | null>(null);
	const tabs = $derived(moving ?? saved);
	/** Letting go of a dragged icon is not a press. */
	let dragged = false;
	const sorting = createSorting(
		(from, to) => {
			dragged = true;
			moving = moved(tabs, from, to);
		},
		() => {
			if (moving) layout.sortTabs(moving.map(one => one.id));
			moving = null;
		},
		true,
	);
	const Current = $derived(tabs.find(one => one.id === tab)?.view);
	const id = $props.id();

	$effect(() => void app.library.open(story.id));
	// The row may be longer than its place.
	$effect(() => {
		const one = document.getElementById(`${id}-${tab}`);
		if (one?.parentElement) one.parentElement.scrollLeft = one.offsetLeft - (one.parentElement.clientWidth - one.offsetWidth) / 2;
	});
	function onkeydown(e: KeyboardEvent) {
		const step = { ArrowLeft: -1, ArrowRight: 1 }[e.key];
		if (!step) return;
		e.preventDefault();
		const at = tabs.findIndex(one => one.id === tab);
		if (e.shiftKey) {
			if (at + step in tabs) layout.sortTabs(moved(tabs, at, at + step).map(one => one.id));
		} else app.panel = tabs[(at + step + tabs.length) % tabs.length].id;
		void tick().then(() => document.getElementById(`${id}-${tab}`)?.focus());
	}
</script>

<aside aria-label={t("side.right")} data-region="panel">
	<div class="bar" class:touch={layout.narrow} data-tauri-drag-region>
	<div class="tabs" data-drag {@attach sorting.list} role="tablist" aria-label={t("side.right")} tabindex="-1" data-tauri-drag-region {onkeydown} onwheel={e => (e.currentTarget.scrollLeft += e.deltaY || e.deltaX)}>
		{#each tabs as one, i (one.id)}
			<button type="button" class="sc-press sc-press-inset sc-tab" role="tab" class:held={sorting.held === i && moving} id="{id}-{one.id}" aria-selected={tab === one.id} aria-controls="{id}-panel" tabindex={tab === one.id ? 0 : -1} aria-label={t(`side.${one.id}`)} title={t(`side.${one.id}`)} onpointerdown={e => ((dragged = false), sorting.grip(i).onpointerdown(e))} onclick={() => dragged || (app.panel = one.id)}><Icon name={one.icon} /></button>
		{/each}
	</div>
	{#if layout.narrow}<IconButton icon="close" label={t("side.close")} onclick={() => router.closeDrawer()} />{/if}
	</div>
	<div class="content" role="tabpanel" id="{id}-panel" aria-labelledby="{id}-{tab}">
		<!-- Another persona reads every panel anew: nothing shown for the one before stays. -->
		{#key `${story.id}:${app.personaEpoch}`}
			{#if tab === "phone"}<Phone {story} bare={layout.narrow} />{:else if Current}<Current {story} />{:else}<Overview {story} onpreset={() => (app.panel = "context")} onscripts={() => (app.panel = "scripts")} />{/if}
		{/key}
	</div>
	{#if !layout.narrow}<MusicStatus />{/if}
</aside>

<style>
	aside {
		position: relative;
		display: flex;
		flex-direction: column;
		height: 100%;
		padding: var(--safe-top) var(--safe-right) var(--safe-bottom) 0;
	}
	.bar {
		display: flex;
		flex-shrink: 0;
		align-items: center;
		height: var(--height-bar);
		padding: 0 calc(var(--space-10) + var(--window-buttons)) 0 var(--space-10);
	}
	.tabs {
		position: relative;
		display: flex;
		flex: 1;
		align-items: center;
		min-width: 0;
		height: 100%;
		overflow-x: auto;
		overflow-y: hidden;
		scrollbar-width: none;
		/* A finger moves the icons here. */
		touch-action: none;
	}
	[role="tab"] {
		--press-ink: var(--color-text-soft);
		--tab-inset: var(--space-8);
		display: grid;
		flex: 1 0 var(--height-control);
		place-items: center;
		max-width: var(--height-bar);
		height: var(--height-control);
		border-radius: var(--radius-control);
	}
	/* On a phone every tab is in sight. */
	.touch [role="tab"] {
		flex: 1 1 0;
		min-width: 0;
	}
	.held {
		background-color: var(--color-accent-soft);
	}
	.content {
		flex: 1;
		min-height: 0;
		overflow: hidden auto;
		/* The bar always has its room, and the panels leave that much less, so both sides look the same. */
		scrollbar-gutter: stable;
		--panel-end: var(--space-10);
	}
	/* Its end can be scrolled out from under the name of the song. */
	.content:has(~ :global(.status)) {
		padding-bottom: calc(var(--height-control-small) + var(--space-12));
	}
	.content::-webkit-scrollbar {
		width: var(--space-10);
	}
	.content::-webkit-scrollbar-thumb {
		border: var(--stroke-thick) solid transparent;
		border-radius: var(--radius-round);
		background: var(--color-line-strong) content-box;
	}
</style>
