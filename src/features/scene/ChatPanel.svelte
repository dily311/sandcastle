<script lang="ts">
	import { _ } from "svelte-i18n";
	import { X } from "@lucide/svelte";
	import SidePanel from "$/app/SidePanel.svelte";
	import ChatCastTab from "$/features/cast/ChatCastTab.svelte";
	import MemoryPanel from "$/features/memory/MemoryPanel.svelte";
	import type { MemoryStore } from "$/features/memory/memoryStore.svelte";
	import type { MemoryTabId } from "$/features/memory/types";
	import { IconButton } from "$shared/ui";
	import BookmarkList from "./BookmarkList.svelte";
	import BranchTree from "./BranchTree.svelte";
	import ChatTocTab from "./ChatTocTab.svelte";
	import type { SceneStore } from "./sceneStore.svelte";
	import type { ActorRef, StorySummary } from "./types";

	export type ScenePanelKind = "memory" | "branches" | "bookmarks" | "toc" | "cast";

	interface Props {
		kind: ScenePanelKind;
		story: StorySummary;
		store: SceneStore;
		memory: MemoryStore;
		memoryPeople: ActorRef[];
		memoryToday: string;
		memoryTab?: MemoryTabId;
		readingSeq?: number | null;
		onjump: (seq: number) => void;
		oneditbookmark: (seq: number, note: string | null) => Promise<void> | void;
		onremovebookmark: (seq: number) => Promise<void> | void;
		oncastchange?: () => void;
		onclose: () => void;
	}

	let {
		kind,
		story,
		store,
		memory,
		memoryPeople,
		memoryToday,
		memoryTab = $bindable<MemoryTabId>("diary"),
		readingSeq = null,
		onjump,
		oneditbookmark,
		onremovebookmark,
		oncastchange,
		onclose,
	}: Props = $props();

	let tocShowBookmarks = $state(false);
</script>

{#if kind === "memory"}
	<MemoryPanel
		storyId={story.id}
		personaId={story.persona}
		people={memoryPeople}
		today={memoryToday}
		store={memory}
		bind:tab={memoryTab}
		{onjump}
		{onclose}
	/>
{:else if kind === "branches"}
	<SidePanel label={$_("scene.branchTree.panelAria")} tabs={[]} {onclose}>
		<header class="panel-head">
			<span class="panel-heading">{$_("scene.branchTree.title")}</span>
			<IconButton label={$_("scene.branchTree.closeAria")} size="sm" onclick={onclose}><X /></IconButton>
		</header>
		<BranchTree
			tree={store.branchTree}
			loading={store.branchesLoading}
			activeStoryId={story.id}
			activeLastSeq={store.events.at(-1)?.seq ?? 0}
			stories={store.stories}
			onopen={(id) => void store.selectStory(id)}
		/>
	</SidePanel>
{:else if kind === "bookmarks"}
	<SidePanel label={$_("scene.bookmarks.panelAria")} tabs={[]} {onclose}>
		<header class="panel-head">
			<span class="panel-heading">
				{$_("scene.bookmarks.title")}
				{#if store.bookmarks.length > 0}
					<span class="panel-count">{$_("scene.bookmarks.count", { values: { count: store.bookmarks.length } })}</span>
				{/if}
			</span>
			<IconButton label={$_("scene.bookmarks.closeAria")} size="sm" onclick={onclose}><X /></IconButton>
		</header>
		<BookmarkList
			bookmarks={store.bookmarks}
			events={store.events}
			loading={store.bookmarksLoading}
			{onjump}
			oneditnote={oneditbookmark}
			onremove={onremovebookmark}
		/>
	</SidePanel>
{:else if kind === "toc"}
	<SidePanel label={$_("chatView.tabToc")} tabs={[]} {onclose}>
		<header class="panel-head">
			<span class="panel-heading">{$_("chatView.tabToc")}</span>
			<IconButton label={$_("common.close")} size="sm" onclick={onclose}><X /></IconButton>
		</header>
		<div class="toc-wrap">
			<ChatTocTab
				events={store.events}
				chapters={memory.chapters}
				bookmarks={store.bookmarks}
				{readingSeq}
				{onjump}
				bind:showBookmarks={tocShowBookmarks}
			>
				{#snippet bookmarksView()}
					<BookmarkList
						bookmarks={store.bookmarks}
						events={store.events}
						loading={store.bookmarksLoading}
						{onjump}
						oneditnote={oneditbookmark}
						onremove={onremovebookmark}
					/>
				{/snippet}
			</ChatTocTab>
		</div>
	</SidePanel>
{:else if kind === "cast"}
	<SidePanel label={$_("chatView.tabCast")} tabs={[]} {onclose}>
		<header class="panel-head">
			<span class="panel-heading">{$_("chatView.tabCast")}</span>
			<IconButton label={$_("common.close")} size="sm" onclick={onclose}><X /></IconButton>
		</header>
		<div class="panel-body">
			<ChatCastTab conversationId={story.id} onchange={oncastchange} />
		</div>
	</SidePanel>
{/if}

<style>
	.panel-head {
		display: flex;
		align-items: center;
		justify-content: space-between;
		gap: var(--space-2);
		min-height: 44px;
		padding: var(--space-2) var(--space-3) var(--space-2) var(--space-4);
		border-bottom: 1px solid var(--border);
		flex: none;
	}
	.panel-heading {
		display: inline-flex;
		align-items: baseline;
		gap: var(--space-2);
		font-size: var(--text-sm);
		font-weight: 600;
		color: var(--text-muted);
	}
	.panel-count {
		font-size: var(--text-xs);
		font-weight: 500;
		color: var(--text-faint);
	}
	.toc-wrap {
		display: flex;
		flex-direction: column;
		flex: 1;
		min-height: 0;
	}
</style>
