<script lang="ts">
	import { _ } from "svelte-i18n";
	import { BookOpen, Compass, ListChecks, ListTree } from "@lucide/svelte";
	import SidePanel from "$/app/SidePanel.svelte";
	import type { PanelTab } from "$/app/panel.svelte";
	import type { ActorRef } from "$/features/scene/types";
	import ChaptersTab from "./ChaptersTab.svelte";
	import DiaryTab from "./DiaryTab.svelte";
	import type { MemoryStore } from "./memoryStore.svelte";
	import OpenItemsTab from "./OpenItemsTab.svelte";
	import ThreeLayerTab from "./ThreeLayerTab.svelte";
	import type { MemoryTabId } from "./types";

	interface Props {
		storyId: string;
		personaId: string | null;
		people: ActorRef[];
		today: string;
		store: MemoryStore;
		tab?: MemoryTabId;
		embedded?: boolean;
		onjump: (seq: number) => void;
		onclose?: () => void;
	}

	let {
		storyId,
		personaId,
		people,
		today,
		store,
		tab = $bindable<MemoryTabId>("diary"),
		embedded = false,
		onjump,
		onclose,
	}: Props = $props();

	const tabs = $derived<PanelTab[]>([
		{ id: "diary", label: $_("memory.panel.tabs.diary"), icon: BookOpen },
		{ id: "tracker", label: "트래커", icon: Compass },
		{ id: "open", label: $_("memory.panel.tabs.open"), icon: ListChecks },
		{ id: "toc", label: $_("memory.panel.tabs.toc"), icon: ListTree },
	]);
</script>

{#snippet body()}
	{#if tab === "diary"}
		<DiaryTab {storyId} {personaId} {people} {today} {store} {onjump} />
	{:else if tab === "tracker"}
		<ThreeLayerTab {storyId} {people} />
	{:else if tab === "open"}
		<OpenItemsTab {storyId} {personaId} {store} {onjump} />
	{:else}
		<ChaptersTab {storyId} {store} {onjump} />
	{/if}
{/snippet}

{#if embedded}
	<div class="mem-panel" role="region" aria-label={$_("memory.panel.aria")}>
		<div class="mem-subtabs" role="tablist" aria-label={$_("memory.panel.aria")}>
			{#each tabs as t (t.id)}
				<button
					type="button"
					role="tab"
					class="mem-subtab"
					class:on={tab === t.id}
					aria-selected={tab === t.id}
					onclick={() => (tab = t.id as MemoryTabId)}
				>
					<t.icon /><span>{t.label}</span>
				</button>
			{/each}
		</div>
		<div class="mem-content">{@render body()}</div>
	</div>
{:else}
	<SidePanel
		label={$_("memory.panel.aria")}
		{tabs}
		activeTab={tab}
		inlineTabs
		ontabchange={(id) => (tab = id as MemoryTabId)}
		{onclose}
	>
		{@render body()}
	</SidePanel>
{/if}

<style>
	.mem-panel {
		display: flex;
		flex-direction: column;
		flex: 1;
		min-height: 0;
		min-width: 0;
	}
	.mem-subtabs {
		display: flex;
		align-items: center;
		gap: 2px;
		padding: var(--space-2) var(--space-3);
		border-bottom: 1px solid var(--border);
		flex: none;
	}
	.mem-subtab {
		flex: 1;
		display: inline-flex;
		align-items: center;
		justify-content: center;
		gap: 4px;
		height: 28px;
		padding: 0 var(--space-2);
		border: none;
		border-radius: var(--radius-xs);
		background: transparent;
		color: var(--text-muted);
		font: inherit;
		font-size: var(--text-xs);
		font-weight: 500;
		cursor: pointer;
	}
	.mem-subtab :global(svg) {
		width: 14px;
		height: 14px;
		flex: none;
	}
	.mem-subtab:hover {
		background: var(--surface-hover);
		color: var(--text);
	}
	.mem-subtab.on {
		background: var(--accent-soft);
		color: var(--accent-text);
		font-weight: 600;
	}
	.mem-subtab.on :global(svg) {
		color: var(--accent);
	}
	.mem-content {
		display: contents;
	}
</style>
