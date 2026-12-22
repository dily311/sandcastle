<script lang="ts">
	import type { StoryRecordV1_Serialize as Story } from "$/lib/bindings";
	import { t } from "$/i18n/index.svelte";
	import Icon from "$/ui/Icon.svelte";
	import Appearance from "./side/Appearance.svelte";
	import Cast from "./side/Cast.svelte";
	import Chapters from "./side/Chapters.svelte";
	import Context from "./side/Context.svelte";
	import Memories from "./side/Memories.svelte";
	import Overview from "./side/Overview.svelte";
	import Phone from "./side/Phone.svelte";
	import Pictures from "./side/Pictures.svelte";
	import Times from "./side/Times.svelte";
	import World from "./side/World.svelte";
	import { useApp } from "./state.svelte";

	let { story }: { story: Story } = $props();
	const app = useApp();
	const tabs = [
		{ id: "overview", icon: "general", view: null },
		{ id: "chapters", icon: "list", view: Chapters },
		{ id: "timeline", icon: "branch", view: Times },
		{ id: "cast", icon: "characters", view: Cast },
		{ id: "memory", icon: "memory", view: Memories },
		{ id: "phone", icon: "phone", view: Phone },
		{ id: "context", icon: "gauge", view: Context },
		{ id: "pictures", icon: "image", view: Pictures },
		{ id: "world", icon: "world", view: World },
		{ id: "appearance", icon: "theme", view: Appearance },
	] as const;
	type Tab = (typeof tabs)[number]["id"];
	let tab = $state<Tab>("overview");
	const Current = $derived(tabs.find(one => one.id === tab)?.view);
	const id = $props.id();

	$effect(() => void app.library.open(story.id));
	function onkeydown(e: KeyboardEvent) {
		const step = { ArrowLeft: -1, ArrowRight: 1 }[e.key];
		if (!step) return;
		e.preventDefault();
		const at = tabs.findIndex(one => one.id === tab);
		tab = tabs[(at + step + tabs.length) % tabs.length].id;
		const next = document.getElementById(`${id}-${tab}`);
		next?.focus();
		next?.scrollIntoView?.({ inline: "nearest", block: "nearest" });
	}
</script>

<aside aria-label={t("side.right")}>
	<div class="tabs" role="tablist" aria-label={t("side.right")} tabindex="-1" {onkeydown}>
		{#each tabs as one (one.id)}
			<button type="button" role="tab" id="{id}-{one.id}" aria-selected={tab === one.id} aria-controls="{id}-panel" tabindex={tab === one.id ? 0 : -1} aria-label={t(`side.${one.id}`)} title={t(`side.${one.id}`)} onclick={() => (tab = one.id)}><Icon name={one.icon} /></button>
		{/each}
	</div>
	<div class="content" role="tabpanel" id="{id}-panel" aria-labelledby="{id}-{tab}">
		{#key story.id}
			{#if Current}<Current {story} />{:else}<Overview {story} onpreset={() => (tab = "context")} />{/if}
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
	.tabs {
		display: flex;
		flex-shrink: 0;
		align-items: center;
		height: var(--topbar-height);
		padding: 0 var(--space-2);
		overflow-x: auto;
		scrollbar-width: none;
		/* Sliding along the tabs is not closing the drawer. */
		touch-action: pan-x;
	}
	[role="tab"] {
		display: grid;
		flex: 1 0 1.875rem;
		place-items: center;
		max-width: 2.5rem;
		height: 2.125rem;
		padding: 0;
		border: 0;
		border-radius: var(--radius-sm);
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
	.content {
		flex: 1;
		min-height: 0;
		overflow-y: auto;
	}
</style>
