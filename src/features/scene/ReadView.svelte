<script lang="ts">
	import { tick } from "svelte";
	import { _ } from "svelte-i18n";
	import { BookOpen, GitBranch, ListTree, PenLine } from "@lucide/svelte";
	import { layout } from "$/app/layout.svelte";
	import { nav } from "$/app/nav.svelte";
	import { panel } from "$/app/panel.svelte";
	import SidePanel from "$/app/SidePanel.svelte";
	import { theme } from "$/app/theme.svelte";
	import { titlebarMenu } from "$/app/titlebarMenu.svelte";
	import { cgVariants, pickVariants } from "$/features/character/cgVariants";
	import { library } from "$/features/character/library.svelte";
	import type { MemoryStore } from "$/features/memory/memoryStore.svelte";
	import type { MemoryTabId } from "$/features/memory/types";
	import { fileSrc, imageSrc } from "$shared/ipc/file";
	import { toasts } from "$shared/stores/toast.svelte";
	import { EmptyState } from "$shared/ui";
	import ChatPanel from "./ChatPanel.svelte";
	import MessageItem from "./MessageItem.svelte";
	import { anchorIn, getReadPos, messageAtMiddle, scrollToPos, setReadPos } from "./readPos";
	import type { SceneStore } from "./sceneStore.svelte";
	import SelectionMenu from "./SelectionMenu.svelte";
	import type { SceneEvent } from "./types";

	interface Props {
		store: SceneStore;
		memory: MemoryStore;
		embedded?: boolean;
		onExitReadMode: () => void;
	}

	let { store, memory, embedded = false, onExitReadMode }: Props = $props();

	const activeStory = $derived(store.activeStory);
	const mainCharId = $derived(activeStory?.people?.[0] ?? null);
	const showAvatars = $derived(theme.chat.showAvatars);
	const bookmarkedMap = $derived(new Map(store.bookmarks.map((b) => [b.seq, b])));
	const chapterMap = $derived(new Map(memory.chapters.map((c, i) => [c.seq, { num: i + 1, title: c.title }])));

	const PAGE = 80;
	let shownFrom = $state(-1);
	const start = $derived.by(() => {
		const len = store.events.length;
		return shownFrom < 0 ? Math.max(0, len - PAGE) : Math.min(shownFrom, len);
	});
	const visible = $derived(store.events.slice(start));

	let scroller: HTMLDivElement | undefined = $state();
	let restoring = true;
	let saveTimer: ReturnType<typeof setTimeout> | undefined;
	let readingSeq = $state<number | null>(null);
	let highlightedSeq = $state<number | null>(null);
	let highlightTimer: ReturnType<typeof setTimeout> | undefined;
	let memoryTab = $state<MemoryTabId>("diary");

	// Read-mode panel tabs (1.0: toc, branches)
	$effect(() =>
		panel.register(
			[
				{ id: "toc", label: $_("chatExtra.readView.toc"), icon: ListTree },
				{ id: "branches", label: $_("chatExtra.readView.branches"), icon: GitBranch },
			],
			"toc",
		),
	);

	// Titlebar ⋮ menu action to return to chat mode
	$effect(() =>
		titlebarMenu.register(() => [
			{
				label: $_("chatExtra.readView.toChatMode"),
				icon: PenLine,
				onselect: onExitReadMode,
			},
		]),
	);

	const imageVariants = $derived(
		mainCharId
			? cgVariants(
					(library.images[mainCharId] ?? []).map((i) => ({ key: i.key, src: imageSrc(i) ?? null, folder: i.folder })),
					false,
					library.assetVersion[mainCharId] ?? null,
				)
			: {},
	);

	function ownerOf(ev: SceneEvent) {
		if (ev.kind === "assistant") return library.character(ev.actor?.id ?? mainCharId);
		if (ev.kind === "user" || ev.kind === "image") {
			return library.persona(ev.actor?.id ?? activeStory?.persona) ?? library.persona(library.defaultPersonaId);
		}
		return undefined;
	}

	function avatarOf(ev: SceneEvent): string | null | undefined {
		if (!showAvatars) return undefined;
		const path = ownerOf(ev)?.avatar;
		return path ? fileSrc(path) : null;
	}

	function savePos(storyId = activeStory?.id) {
		clearTimeout(saveTimer);
		if (!storyId || restoring || !scroller) return;
		const pos = anchorIn(scroller);
		if (pos) setReadPos(storyId, pos);
	}

	function trackReading() {
		if (!scroller) return;
		const mid = messageAtMiddle(scroller);
		if (!mid) {
			readingSeq = null;
			return;
		}
		const n = Number(mid.split("-").at(-1));
		readingSeq = Number.isFinite(n) ? n : null;
	}

	async function showEarlier(target = Math.max(0, start - PAGE)) {
		if (!scroller || start === 0) return;
		const before = scroller.scrollHeight - scroller.scrollTop;
		shownFrom = Math.max(0, target);
		await tick();
		if (scroller) scroller.scrollTop = scroller.scrollHeight - before;
	}

	function onscroll() {
		if (!scroller) return;
		if (scroller.scrollTop < 300 && start > 0) void showEarlier();
		trackReading();
		clearTimeout(saveTimer);
		saveTimer = setTimeout(() => savePos(), 400);
	}

	$effect(() => {
		const storyId = activeStory?.id;
		const len = store.events.length;
		if (!storyId || !len) return;
		restoring = true;
		shownFrom = -1;
		void (async () => {
			const pos = getReadPos(storyId);
			const at = pos ? store.events.findIndex((e) => `${e.story}-${e.seq}` === pos.messageId) : -1;
			shownFrom = Math.max(0, Math.min(at >= 0 ? at - 5 : Infinity, len - PAGE));
			await tick();
			if (scroller && !(pos && at >= 0 && scrollToPos(scroller, pos))) {
				scroller.scrollTop = scroller.scrollHeight;
			}
			restoring = false;
			trackReading();
		})();
		return () => {
			savePos(storyId);
			clearTimeout(highlightTimer);
		};
	});

	$effect(() => {
		if (panel.open && panel.tab === "branches" && activeStory?.id) void store.loadBranches(activeStory.id);
	});


	async function jumpTo(seq: number) {
		if (layout.narrow && panel.open) panel.toggle();
		const at = store.events.findIndex((e) => e.seq === seq);
		if (at >= 0 && at < start) {
			shownFrom = Math.max(0, at - 5);
			await tick();
		}
		await tick();
		const target = scroller?.querySelector<HTMLElement>(`[data-no="${seq}"]`);
		if (!target) return;
		if (typeof target.scrollIntoView === "function") {
			target.scrollIntoView({ behavior: "smooth", block: "center" });
		}
		highlightedSeq = seq;
		clearTimeout(highlightTimer);
		highlightTimer = setTimeout(() => {
			if (highlightedSeq === seq) highlightedSeq = null;
		}, 1800);
	}

	function openBranch(id: string) {
		if (embedded) void nav.go({ page: "scene", storyId: id });
		else void store.selectStory(id);
	}

	async function handleFork(seq: number) {
		try {
			const created = await store.forkAt(seq);
			if (created) {
				if (embedded) void nav.go({ page: "scene", storyId: created });
				toasts.show({ tone: "success", message: $_("scene.msgItem.branchCreatedToast") });
				onExitReadMode();
			}
		} catch {
			// handled by IPC client
		}
	}

	async function handleSelectionBookmark(seq: number, text: string) {
		try {
			await store.addBookmark(seq, text);
			toasts.show({ tone: "success", message: $_("scene.bookmarks.addedToast") });
		} catch {
			// handled by IPC client
		}
	}

	async function handleEditBookmarkNote(seq: number, note: string | null) {
		try {
			await store.addBookmark(seq, note);
			toasts.show({ tone: "success", message: $_("scene.bookmarks.noteSavedToast") });
		} catch {
			// handled by IPC client
		}
	}

	async function handleRemoveBookmark(seq: number) {
		try {
			await store.removeBookmark(seq);
			toasts.show({ tone: "info", message: $_("scene.bookmarks.removedToast") });
		} catch {
			// handled by IPC client
		}
	}

	const memoryPeople = $derived.by(() => {
		if (!activeStory) return [];
		if (activeStory.castActors?.length) return activeStory.castActors;
		return activeStory.people.map((id) => ({ id, name: id }));
	});
	const memoryToday = $derived(new Date().toISOString().slice(0, 10));
</script>

<div class="chat sc-chat sc-read no-list" class:no-panel={!panel.open || !activeStory || layout.narrow}>
	<section class="reader">
		<div class="scroll sc-chat-scroll" bind:this={scroller} {onscroll}>
			{#if !activeStory}
				<EmptyState title={$_("chatExtra.readView.notFoundTitle")} description={$_("chatExtra.readView.notFoundDesc")}>
					{#snippet icon()}<BookOpen />{/snippet}
				</EmptyState>
			{:else}
				<article class="text sc-chat-log">
					{#if !store.events.length}
						<p class="empty">{$_("chatExtra.readView.noMessages")}</p>
					{/if}
					{#if start > 0}
						<button type="button" class="earlier" onclick={() => void showEarlier()}>
							{$_("chatExtra.readView.showEarlier", { values: { count: Math.min(PAGE, start) } })}
							<small>{$_("chatExtra.readView.aheadCount", { values: { count: start } })}</small>
						</button>
					{/if}
					{#each visible as event, j (`${event.story}:${event.seq}`)}
						{@const ch = chapterMap.get(event.seq)}
						{#if ch}
							<h2 class="chapter sc-chapter" id="chapter-{event.seq}">
								<span>{$_("chatExtra.readView.chapterNo", { values: { no: ch.num } })}</span>{ch.title}
							</h2>
						{/if}
						<MessageItem
							readonly
							{event}
							avatar={avatarOf(event)}
							avatarFit={ownerOf(event)?.avatarFit}
							avatarColor={ownerOf(event)?.color ?? null}
							{mainCharId}
							images={pickVariants(imageVariants, `${event.story}:${event.seq}`)}
							isLast={start + j === store.events.length - 1}
							bookmarked={bookmarkedMap.has(event.seq)}
							bookmark={bookmarkedMap.get(event.seq) ?? null}
							jumped={highlightedSeq === event.seq}
							onfork={(seq) => void handleFork(seq)}
						/>
					{/each}
				</article>
			{/if}
		</div>
	</section>

	{#if panel.open && activeStory}
		<SidePanel label={$_("chatExtra.readView.panelAria")} inlineTabs={!embedded}>
			{#key activeStory.id}
				<ChatPanel
					onopenstory={openBranch}
					story={activeStory}
					{store}
					{memory}
					memoryEnabled={false}
					{memoryPeople}
					{memoryToday}
					bind:memoryTab
					presenceOptions={[]}
					{readingSeq}
					onjump={(seq) => void jumpTo(seq)}
					oneditbookmark={handleEditBookmarkNote}
					onremovebookmark={handleRemoveBookmark}
					onsetpresence={() => {}}
					onpreviewprompt={() => {}}
				/>
			{/key}
		</SidePanel>
	{/if}

	<SelectionMenu {scroller} onbookmark={handleSelectionBookmark} />
</div>

<style>
	.chat {
		display: grid;
		grid-template-columns: 280px minmax(0, 1fr) var(--panel-width);
		grid-template-rows: minmax(0, 1fr);
		height: 100%;
		min-width: 0;
	}
	.chat.no-list {
		grid-template-columns: minmax(0, 1fr) var(--panel-width);
	}
	.chat.no-list.no-panel {
		grid-template-columns: minmax(0, 1fr);
	}
	.reader {
		position: relative;
		display: flex;
		flex-direction: column;
		min-width: 0;
		min-height: 0;
		background: var(--surface);
	}
	.scroll {
		flex: 1;
		overflow: auto;
	}
	.text {
		display: flex;
		flex-direction: column;
		gap: var(--space-2);
		max-width: var(--page-reading);
		margin: 0 auto;
		padding: var(--space-6) var(--space-6) var(--space-10);
		font-size: 15.5px;
		line-height: 1.85;
	}
	.empty {
		padding: var(--space-10) 0;
		text-align: center;
		color: var(--text-faint);
	}
	.earlier {
		display: block;
		margin: 0 auto var(--space-4);
		padding: var(--space-2) var(--space-4);
		border: 1px solid var(--border);
		border-radius: var(--radius-full, 999px);
		background: var(--surface);
		color: var(--text-muted);
		font: inherit;
		font-size: var(--text-sm);
		cursor: pointer;
	}
	.earlier small {
		color: var(--text-faint);
	}
	.chapter {
		display: flex;
		flex-direction: column;
		align-items: center;
		margin: var(--space-8) 0 var(--space-4);
		font-size: var(--text-xl);
		text-align: center;
		scroll-margin-top: var(--space-6);
	}
	.chapter:first-child {
		margin-top: 0;
	}
	.chapter span {
		font-size: var(--text-xs);
		letter-spacing: 0.2em;
		font-weight: 700;
		color: var(--accent-text);
	}
	:global(:root[data-bg-image]) .reader {
		background: transparent;
		isolation: isolate;
	}
	:global(:root[data-bg-image]) .text {
		min-height: 100%;
		background: color-mix(
			in srgb,
			var(--chat-bg-scrim-color, var(--bg-solid, var(--bg))) calc(var(--chat-bg-scrim-alpha, 0.35) * 100%),
			transparent
		);
	}
	:global(:root[data-bg-image]) .scroll {
		position: relative;
		z-index: 1;
	}
	:global(:root[data-bg-image]) .earlier {
		background: color-mix(in oklab, var(--bg-solid, var(--bg)) 62%, transparent);
		border-color: color-mix(in oklab, var(--text) 16%, transparent);
		backdrop-filter: blur(10px);
		-webkit-backdrop-filter: blur(10px);
	}
</style>
