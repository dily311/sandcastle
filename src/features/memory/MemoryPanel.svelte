<script lang="ts">
	import { _ } from "svelte-i18n";
	import { BookOpen, ListChecks, ListTree } from "@lucide/svelte";
	import SidePanel from "$/app/SidePanel.svelte";
	import type { PanelTab } from "$/app/panel.svelte";
	import type { ActorRef } from "$/features/scene/types";
	import ChaptersTab from "./ChaptersTab.svelte";
	import DiaryTab from "./DiaryTab.svelte";
	import type { MemoryStore } from "./memoryStore.svelte";
	import OpenItemsTab from "./OpenItemsTab.svelte";
	import type { MemoryTabId } from "./types";

	interface Props {
		storyId: string;
		personaId: string | null;
		people: ActorRef[];
		today: string;
		store: MemoryStore;
		tab?: MemoryTabId;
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
		onjump,
		onclose,
	}: Props = $props();

	const tabs = $derived<PanelTab[]>([
		{ id: "diary", label: $_("memory.panel.tabs.diary"), icon: BookOpen },
		{ id: "open", label: $_("memory.panel.tabs.open"), icon: ListChecks },
		{ id: "toc", label: $_("memory.panel.tabs.toc"), icon: ListTree },
	]);
</script>

<SidePanel
	label={$_("memory.panel.aria")}
	{tabs}
	activeTab={tab}
	ontabchange={(id) => (tab = id as MemoryTabId)}
	{onclose}
>
	{#if tab === "diary"}
		<DiaryTab {storyId} {personaId} {people} {today} {store} {onjump} />
	{:else if tab === "open"}
		<OpenItemsTab {storyId} {personaId} {store} {onjump} />
	{:else}
		<ChaptersTab {storyId} {store} {onjump} />
	{/if}
</SidePanel>
