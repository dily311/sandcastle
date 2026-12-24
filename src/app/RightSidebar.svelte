<script lang="ts">
	import { tick } from "svelte";
	import type { StoryRecordV1_Serialize as Story } from "$/lib/bindings";
	import { t } from "$/i18n/index.svelte";
	import Icon from "$/ui/Icon.svelte";
	import IconButton from "$/ui/IconButton.svelte";
	import { createSorting, moved } from "$/ui/sorting.svelte";
	import Appearance from "./side/Appearance.svelte";
	import Cast from "./side/Cast.svelte";
	import Chapters from "./side/Chapters.svelte";
	import Context from "./side/Context.svelte";
	import Memories from "./side/Memories.svelte";
	import Overview from "./side/Overview.svelte";
	import Phone from "./side/Phone.svelte";
	import Pictures from "./side/Pictures.svelte";
	import Status from "./side/Status.svelte";
	import Branches from "./side/Branches.svelte";
	import { useApp } from "./state.svelte";

	let { story }: { story: Story } = $props();
	const app = useApp();
	const { layout, router } = app;
	const all = [
		{ id: "overview", icon: "general", view: null },
		{ id: "context", icon: "gauge", view: Context },
		{ id: "chapters", icon: "list", view: Chapters },
		{ id: "timeline", icon: "branch", view: Branches },
		{ id: "memory", icon: "memory", view: Memories },
		{ id: "pictures", icon: "image", view: Pictures },
		{ id: "cast", icon: "characters", view: Cast },
		{ id: "status", icon: "status", view: Status },
		{ id: "appearance", icon: "theme", view: Appearance },
		{ id: "phone", icon: "phone", view: Phone },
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
	/** Panels with something of their own beside the title, or none. */
	const titled: Tab[] = ["context", "chapters", "phone"];

	$effect(() => void app.library.open(story.id));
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

<aside aria-label={t("side.right")}>
	<div class="bar">
	<div class="tabs" data-drag {@attach sorting.list} role="tablist" aria-label={t("side.right")} tabindex="-1" {onkeydown}>
		{#each tabs as one, i (one.id)}
			<button type="button" role="tab" class:held={sorting.held === i && moving} id="{id}-{one.id}" aria-selected={tab === one.id} aria-controls="{id}-panel" tabindex={tab === one.id ? 0 : -1} aria-label={t(`side.${one.id}`)} title={t(`side.${one.id}`)} onpointerdown={e => ((dragged = false), sorting.grip(i).onpointerdown(e))} onclick={() => dragged || (app.panel = one.id)}><Icon name={one.icon} /></button>
		{/each}
	</div>
	{#if layout.narrow}<IconButton icon="close" label={t("side.close")} onclick={() => router.closeDrawer()} />{/if}
	</div>
	<div class="content" role="tabpanel" id="{id}-panel" aria-labelledby="{id}-{tab}">
		{#if !titled.includes(tab)}<h2>{t(`side.${tab}`)}</h2>{/if}
		{#key story.id}
			{#if tab === "phone"}<Phone {story} bare={layout.narrow} />{:else if Current}<Current {story} />{:else}<Overview {story} onpreset={() => (app.panel = "context")} />{/if}
		{/key}
	</div>
</aside>

<style>
	aside {
		display: flex;
		flex-direction: column;
		height: 100%;
		padding: var(--safe-top) var(--safe-right) var(--safe-bottom) 0;
	}
	.bar {
		display: flex;
		flex-shrink: 0;
		align-items: center;
		height: var(--topbar-height);
		padding: 0 var(--space-4);
	}
	.tabs {
		display: flex;
		flex: 1;
		min-width: 0;
		/* A finger moves the icons here. */
		touch-action: none;
	}
	[role="tab"] {
		display: grid;
		flex: 1 1 1.875rem;
		min-width: 0;
		place-items: center;
		max-width: 2.5rem;
		height: var(--control-height);
		padding: 0;
		border: 0;
		border-radius: var(--radius-item);
		background: transparent;
		color: var(--text-secondary);
	}
	[role="tab"]:hover {
		background: var(--bg-hover);
	}
	[aria-selected="true"] {
		background: var(--bg-active);
		color: var(--text-primary);
	}
	.held {
		background: var(--bg-active);
	}
	h2 {
		padding: var(--space-2) var(--space-4) 0;
		font-size: var(--fs-subsection-heading);
		font-weight: var(--fw-bold);
	}
	.content {
		flex: 1;
		min-height: 0;
		overflow-y: auto;
	}
</style>
