<script lang="ts">
	import "$/lib/utils/i18n";
	import { onMount, tick } from "svelte";
	import { _ } from "svelte-i18n";
	import { Bookmark, Brain, FileSearch, GitBranch, ImagePlus, PanelLeft, Plus, Send, Square, X } from "@lucide/svelte";
	import { Button, EmptyState, IconButton, Textarea, Toasts } from "$shared/ui";
	import { toasts } from "$shared/stores/toast.svelte";
	import MemoryPanel from "$/features/memory/MemoryPanel.svelte";
	import SplitChapterDialog from "$/features/memory/SplitChapterDialog.svelte";
	import UsedMemoryDialog from "$/features/memory/UsedMemoryDialog.svelte";
	import { memoryStore, type MemoryStore } from "$/features/memory/memoryStore.svelte";
	import type { MemoryTabId, UsedMemoryRow } from "$/features/memory/types";
	import BookmarkList from "./BookmarkList.svelte";
	import BranchTree from "./BranchTree.svelte";
	import MessageItem from "./MessageItem.svelte";
	import NewStoryDialog from "./NewStoryDialog.svelte";
	import RichText from "./RichText.svelte";
	import SentPromptDialog from "./SentPromptDialog.svelte";
	import { layout } from "$/app/layout.svelte";
	import Sidebar from "$/app/Sidebar.svelte";
	import TypingIndicator from "./TypingIndicator.svelte";
	import { sceneStore, type SceneStore } from "./sceneStore.svelte";
	import type { CreateStoryInput, DraftStatus, PromptPreview, StoryOptions } from "./types";

	let {
		store = sceneStore,
		memory = memoryStore,
		memoryEnabled,
		embedded = false,
		onOpenSettings,
	}: {
		store?: SceneStore;
		memory?: MemoryStore;
		memoryEnabled?: boolean;
		embedded?: boolean;
		onOpenSettings?: () => void;
	} = $props();

	let showList = $state(true);
	const listShown = $derived(!embedded && showList);
	let draft = $state("");
	let composing = false;

	let newStoryOpen = $state(false);
	let newStoryLoading = $state(false);
	let storyOptions = $state<StoryOptions>({ personas: [], cast: [], presets: [], profiles: [] });

	let previewOpen = $state(false);
	let previewLoading = $state(false);
	let previewData = $state<PromptPreview | null>(null);
	let rightPanel = $state<"branches" | "bookmarks" | "memory" | null>(null);
	let memoryDismissed = $state(false);
	let memoryTab = $state<MemoryTabId>("diary");

	let splitSeq = $state<number | null>(null);
	let splitInitialTitle = $state("");
	let splitSaving = $state(false);

	let usedMemorySeq = $state<number | null>(null);
	let usedMemoryLoading = $state(false);
	let usedMemoryRows = $state<UsedMemoryRow[]>([]);
	let usedMemoryError = $state<string | null>(null);

	let illustInput: HTMLInputElement | undefined = $state();
	let addingImage = $state(false);
	let highlightedSeq = $state<number | null>(null);
	let highlightTimer: ReturnType<typeof setTimeout> | undefined;

	const activeStory = $derived(store.activeStory);
	const activeLive = $derived(store.activeLive);
	const activeDraft = $derived(store.activeDraft);
	const isMemoryOn = $derived(memoryEnabled ?? memory.pluginEnabled);
	const activeRightPanel = $derived.by<"branches" | "bookmarks" | "memory" | null>(() => {
		if (!activeStory) return null;
		if (rightPanel === "branches" || rightPanel === "bookmarks") return rightPanel;
		if (rightPanel === "memory") return isMemoryOn ? "memory" : null;
		return isMemoryOn && !memoryDismissed && !layout.narrow ? "memory" : null;
	});
	const showSidePanel = $derived(activeRightPanel !== null);
	const reserveRightCol = $derived(showSidePanel && !(activeRightPanel === "memory" && layout.narrow));
	const bookmarkedSeqs = $derived(new Set(store.bookmarks.map((b) => b.seq)));
	const memoryPeople = $derived.by(() => {
		if (!activeStory) return [];
		if (activeStory.castActors?.length) return activeStory.castActors;
		return activeStory.people.map((id) => ({ id, name: id }));
	});
	const memoryToday = $derived.by(() => {
		const lastAt = store.events.at(-1)?.at;
		const d = lastAt ? new Date(lastAt) : new Date();
		return Number.isFinite(d.getTime()) ? d.toISOString().slice(0, 10) : new Date().toISOString().slice(0, 10);
	});

	let scroller: HTMLDivElement | undefined = $state();
	let stick = true;

	onMount(() => {
		void store.load().catch(() => {});
		if (memoryEnabled === undefined) {
			void memory.loadPluginState().catch(() => {});
		}
		return () => {
			clearTimeout(highlightTimer);
			if (!store.streaming) store.dispose();
		};
	});

	function onscroll() {
		if (!scroller) return;
		stick = scroller.scrollHeight - scroller.scrollTop - scroller.clientHeight < 80;
	}

	async function scrollToEnd(force = false) {
		await tick();
		if (scroller && (force || stick)) {
			scroller.scrollTop = scroller.scrollHeight;
		}
	}

	$effect(() => {
		const storyId = store.activeStoryId;
		if (rightPanel !== "branches" || !storyId) return;
		void store.loadBranches(storyId);
	});

	$effect(() => {
		const storyId = store.activeStoryId;
		if (rightPanel !== "bookmarks" || !storyId) return;
		void store.loadBookmarks(storyId);
	});

	$effect(() => {
		void store.activeStoryId;
		highlightedSeq = null;
		stick = true;
		void scrollToEnd(true);
	});

	$effect(() => {
		void store.events.length;
		void activeLive?.body;
		void Boolean(activeLive);
		void Boolean(activeDraft);
		void scrollToEnd();
	});

	function send() {
		if (!activeStory || store.streaming) return;
		const text = draft.trim();
		if (!text) return;
		draft = "";
		stick = true;
		void store.send(text);
	}

	function onkeydown(e: KeyboardEvent) {
		if (e.key !== "Enter" || e.shiftKey || e.isComposing || composing) return;
		e.preventDefault();
		send();
	}

	async function openNewStory() {
		newStoryOpen = true;
		newStoryLoading = true;
		try {
			storyOptions = await store.loadStoryOptions();
		} catch {
			storyOptions = { personas: [], cast: [], presets: [], profiles: [] };
		} finally {
			newStoryLoading = false;
		}
	}

	async function handleCreateStory(input: CreateStoryInput) {
		await store.createStory(input);
		newStoryOpen = false;
	}

	async function openPreview() {
		if (!activeStory || previewLoading) return;
		previewOpen = true;
		previewLoading = true;
		previewData = null;
		try {
			previewData = await store.previewPrompt(activeStory.id);
		} catch {
			previewData = null;
		} finally {
			previewLoading = false;
		}
	}

	function toggleRightPanel(kind: "branches" | "bookmarks" | "memory") {
		if (kind === "memory") {
			if (activeRightPanel === "memory") {
				rightPanel = null;
				memoryDismissed = true;
			} else {
				memoryDismissed = false;
				rightPanel = "memory";
			}
			return;
		}
		if (rightPanel === kind) {
			rightPanel = null;
			memoryDismissed = true;
		} else {
			rightPanel = kind;
		}
	}

	function openSplitChapter(seq: number) {
		const ev = store.events.find((e) => e.seq === seq);
		splitSeq = seq;
		splitInitialTitle = ev?.body ? ev.body.replace(/\s+/g, " ").trim().slice(0, 24) : "";
	}

	async function handleSplitChapter(title: string) {
		if (!activeStory || splitSeq === null || splitSaving) return;
		splitSaving = true;
		try {
			await memory.splitChapter(activeStory.id, splitSeq, title);
			splitSeq = null;
			memoryTab = "toc";
			memoryDismissed = false;
			rightPanel = "memory";
			toasts.show({ tone: "success", message: $_("memory.toc.splitToast") });
		} catch {
			// toast handled by IPC client
		} finally {
			splitSaving = false;
		}
	}

	async function openUsedMemory(seq: number) {
		if (!activeStory) return;
		usedMemorySeq = seq;
		usedMemoryLoading = true;
		usedMemoryRows = [];
		usedMemoryError = null;
		try {
			usedMemoryRows = await memory.usedMemory(activeStory.id, seq);
		} catch (err) {
			usedMemoryError = err instanceof Error ? err.message : $_("common.unknownError");
		} finally {
			usedMemoryLoading = false;
		}
	}

	async function readFileBytes(file: File): Promise<number[]> {
		if (typeof file.arrayBuffer === "function") {
			return Array.from(new Uint8Array(await file.arrayBuffer()));
		}
		const buffer = await new Promise<ArrayBuffer>((resolve, reject) => {
			const reader = new FileReader();
			reader.onload = () => resolve(reader.result as ArrayBuffer);
			reader.onerror = () => reject(reader.error ?? new Error("Failed to read file"));
			reader.readAsArrayBuffer(file);
		});
		return Array.from(new Uint8Array(buffer));
	}

	async function handlePickIllust(e: Event & { currentTarget: HTMLInputElement }) {
		const input = e.currentTarget;
		const file = input.files?.[0];
		input.value = "";
		if (!file || !activeStory || store.streaming || addingImage) return;
		addingImage = true;
		try {
			const bytes = await readFileBytes(file);
			const added = await store.addImage(file.name, bytes);
			if (added) {
				stick = true;
				toasts.show({ tone: "success", message: $_("scene.illust.addedToast") });
				void scrollToEnd(true);
			}
		} catch {
			// toast handled by IPC client
		} finally {
			addingImage = false;
		}
	}

	async function handleToggleBookmark(seq: number) {
		try {
			const result = await store.toggleBookmark(seq);
			if (result === "added") {
				toasts.show({ tone: "success", message: $_("scene.bookmarks.addedToast") });
			} else if (result === "removed") {
				toasts.show({ tone: "info", message: $_("scene.bookmarks.removedToast") });
			}
		} catch {
			// toast handled by IPC client
		}
	}

	async function handleEditBookmarkNote(seq: number, note: string | null) {
		try {
			await store.addBookmark(seq, note);
			toasts.show({ tone: "success", message: $_("scene.bookmarks.noteSavedToast") });
		} catch {
			// toast handled by IPC client
		}
	}

	async function handleRemoveBookmark(seq: number) {
		try {
			await store.removeBookmark(seq);
			toasts.show({ tone: "info", message: $_("scene.bookmarks.removedToast") });
		} catch {
			// toast handled by IPC client
		}
	}

	async function jumpTo(seq: number) {
		await tick();
		const target =
			scroller?.querySelector<HTMLElement>(`[data-no="${seq}"]`) ??
			document.querySelector<HTMLElement>(`.sc-chat-log [data-no="${seq}"]`);
		if (!target) return;
		stick = false;
		if (typeof target.scrollIntoView === "function") {
			target.scrollIntoView({ behavior: "smooth", block: "center" });
		}
		highlightedSeq = seq;
		clearTimeout(highlightTimer);
		highlightTimer = setTimeout(() => {
			if (highlightedSeq === seq) highlightedSeq = null;
		}, 1800);
	}

	async function handleFork(seq: number) {
		try {
			const created = await store.forkAt(seq);
			if (created) {
				toasts.show({ tone: "success", message: $_("scene.msgItem.branchCreatedToast") });
			}
		} catch {
			// toast handled by IPC client
		}
	}

	function draftStamp(status: DraftStatus): string {
		switch (status) {
			case "cancelled":
				return $_("scene.draft.cancelledStamp");
			case "failed":
				return $_("scene.draft.failedStamp");
			case "denied":
				return $_("scene.draft.deniedStamp");
			case "unknown":
				return $_("scene.draft.unknownStamp");
		}
	}

	function draftNote(status: DraftStatus): string {
		switch (status) {
			case "cancelled":
				return $_("scene.draft.cancelledNote");
			case "failed":
				return $_("scene.draft.failedNote");
			case "denied":
				return $_("scene.draft.deniedNote");
			case "unknown":
				return $_("scene.draft.unknownNote");
		}
	}
</script>

<div class="chat sc-chat" class:no-list={!listShown} class:no-panel={!reserveRightCol}>
	{#if listShown}
		<Sidebar
			stories={store.stories}
			activeStoryId={store.activeStoryId}
			ariaLabel={$_("scene.storyListAria")}
			showNav={false}
			showBottom={false}
			onopen={(id) => void store.selectStory(id)}
			oncreate={() => void openNewStory()}
			onclose={() => (showList = false)}
		/>
	{/if}

	<section class="reader">
		<header class="scene-head">
			<div class="scene-head-left">
				{#if embedded && !layout.sidebar}
					<IconButton label={$_("settings.chrome.openSidebar")} size="sm" variant="soft" onclick={() => layout.toggleSidebar()}>
						<PanelLeft />
					</IconButton>
				{:else if !embedded && !showList}
					<IconButton label={$_("scene.openListAria")} size="sm" variant="soft" onclick={() => (showList = true)}>
						<PanelLeft />
					</IconButton>
				{/if}
				{#if activeStory}
					<h2 class="scene-title">{activeStory.title || $_("scene.untitledStory")}</h2>
				{/if}
			</div>
			{#if activeStory}
				<div class="scene-head-right">
					<Button
						size="sm"
						variant="ghost"
						onclick={() => void openPreview()}
						loading={previewLoading}
						aria-label={$_("scene.previewPrompt.aria")}
					>
						{#snippet icon()}<FileSearch />{/snippet}
						{$_("scene.previewPrompt.button")}
					</Button>
					<Button
						size="sm"
						variant={rightPanel === "bookmarks" ? "soft" : "ghost"}
						active={rightPanel === "bookmarks"}
						aria-pressed={rightPanel === "bookmarks"}
						aria-label={$_("scene.bookmarks.toggleAria")}
						onclick={() => toggleRightPanel("bookmarks")}
					>
						{#snippet icon()}<Bookmark />{/snippet}
						{$_("scene.bookmarks.title")}
					</Button>
					<Button
						size="sm"
						variant={activeRightPanel === "branches" ? "soft" : "ghost"}
						active={activeRightPanel === "branches"}
						aria-pressed={activeRightPanel === "branches"}
						aria-label={$_("scene.branchTree.toggleAria")}
						onclick={() => toggleRightPanel("branches")}
					>
						{#snippet icon()}<GitBranch />{/snippet}
						{$_("scene.branchTree.title")}
					</Button>
					{#if isMemoryOn}
						<Button
							size="sm"
							variant={activeRightPanel === "memory" ? "soft" : "ghost"}
							active={activeRightPanel === "memory"}
							aria-pressed={activeRightPanel === "memory"}
							aria-label={$_("memory.panel.toggleAria")}
							onclick={() => toggleRightPanel("memory")}
						>
							{#snippet icon()}<Brain />{/snippet}
							{$_("memory.panel.title")}
						</Button>
					{/if}
				</div>
			{/if}
		</header>

		<div class="scroll sc-chat-scroll" bind:this={scroller} {onscroll}>
			{#if !activeStory}
				<EmptyState title={$_("scene.noStorySelectedTitle")} description={$_("scene.noStorySelectedDesc")}>
					{#snippet action()}
						<Button size="sm" variant="primary" onclick={() => void openNewStory()}>
							{#snippet icon()}<Plus />{/snippet}
							{$_("scene.newStoryButton")}
						</Button>
					{/snippet}
				</EmptyState>
			{:else}
				<article class="text sc-chat-log">
					{#if !store.events.length && !activeLive && !activeDraft}
						<p class="empty">{$_("scene.emptySceneHint")}</p>
					{/if}
					{#each store.events as event, i (`${event.story}:${event.seq}`)}
						<MessageItem
							{event}
							isLast={i === store.events.length - 1}
							live={activeLive && activeLive.kind !== "send" && activeLive.targetSeq === event.seq ? activeLive : null}
							busy={store.streaming}
							choosing={store.choosing}
							bookmarked={bookmarkedSeqs.has(event.seq)}
							jumped={highlightedSeq === event.seq}
							onchoose={(seq, index) => void store.chooseCandidate(seq, index)}
							onregenerate={(seq) => void store.regenerate(seq)}
							oncontinue={(seq) => void store.continueLast(seq)}
							onfork={(seq) => void handleFork(seq)}
							onbookmark={(seq) => void handleToggleBookmark(seq)}
							onsplitchapter={isMemoryOn ? (seq) => openSplitChapter(seq) : undefined}
							onusedmemory={isMemoryOn ? (seq) => void openUsedMemory(seq) : undefined}
						/>
					{/each}

					{#if activeLive && activeLive.kind === "send"}
						{@const liveInitial = (activeLive.actor.name.trim()[0] ?? "?").toUpperCase()}
						<div class="block ai sc-msg sc-msg-ai sc-msg-live">
							<div class="msg-main">
								<div class="who sc-msg-head">
									<span class="avatar sc-avatar" aria-hidden="true">
										<span class="initial">{liveInitial}</span>
									</span>
									<div class="who-meta">
										<b class="sc-msg-name">{activeLive.actor.name}</b>
										<span class="stamp">{$_("scene.generatingStamp")}</span>
									</div>
								</div>
								<div class="msg-contents">
									{#if activeLive.body}
										<RichText text={activeLive.body} />
									{:else}
										<div class="typing"><TypingIndicator /></div>
									{/if}
								</div>
							</div>
						</div>
					{/if}

					{#if activeDraft && !activeLive}
						{@const draftInitial = (activeDraft.actor.name.trim()[0] ?? "?").toUpperCase()}
						<div
							class="block ai sc-msg sc-msg-ai sc-msg-draft"
							class:is-error={activeDraft.status === "failed" || activeDraft.status === "denied"}
							role={activeDraft.status === "failed" || activeDraft.status === "denied" ? "alert" : "status"}
						>
							<div class="msg-main">
								<div class="who sc-msg-head">
									<span class="avatar sc-avatar" aria-hidden="true">
										<span class="initial">{draftInitial}</span>
									</span>
									<div class="who-meta">
										<b class="sc-msg-name">{activeDraft.actor.name}</b>
										<span class="stamp draft-stamp">{draftStamp(activeDraft.status)}</span>
									</div>
									<IconButton label={$_("scene.draft.dismissAria")} size="sm" onclick={() => store.dismissDraft()}>
										<X />
									</IconButton>
								</div>
								<div class="msg-contents">
									{#if activeDraft.body}
										<RichText text={activeDraft.body} />
									{/if}
									<p class="draft-note">{activeDraft.error || draftNote(activeDraft.status)}</p>
								</div>
							</div>
						</div>
					{/if}
				</article>
			{/if}
		</div>

		<div class="composer sc-composer">
			<form
				class="write"
				onsubmit={(e) => {
					e.preventDefault();
					send();
				}}
			>
				<IconButton
					label={$_("scene.illust.insertLabel")}
					title={$_("scene.illust.insertTitle")}
					disabled={!activeStory || store.streaming || addingImage}
					onclick={() => illustInput?.click()}
				>
					<ImagePlus />
				</IconButton>
				<Textarea
					class="sc-input"
					bind:value={draft}
					rows={1}
					autosize
					maxRows={8}
					placeholder={$_("scene.inputPlaceholder")}
					aria-label={$_("scene.inputAria")}
					disabled={!activeStory}
					{onkeydown}
					oncompositionstart={() => (composing = true)}
					oncompositionend={() => (composing = false)}
				/>
				{#if store.streaming}
					<IconButton
						label={$_("scene.stopGenAria")}
						variant="solid"
						disabled={store.cancelling}
						onclick={() => void store.cancel()}
					>
						<Square />
					</IconButton>
				{:else}
					<IconButton
						class="sc-send-button"
						label={$_("scene.sendAria")}
						variant="solid"
						type="submit"
						disabled={!activeStory || !draft.trim() || store.streaming}
					>
						<Send />
					</IconButton>
				{/if}
			</form>
			{#if activeStory}
				<p class="composer-note">{$_("scene.illust.composerNote")}</p>
			{/if}
			<input
				bind:this={illustInput}
				type="file"
				accept="image/png,image/jpeg,image/webp,image/gif"
				hidden
				onchange={handlePickIllust}
			/>
		</div>
	</section>

	{#if showSidePanel && activeStory}
		{#if activeRightPanel === "memory"}
			<MemoryPanel
				storyId={activeStory.id}
				personaId={activeStory.persona}
				people={memoryPeople}
				today={memoryToday}
				store={memory}
				bind:tab={memoryTab}
				onjump={(seq) => void jumpTo(seq)}
				onclose={() => {
					rightPanel = null;
					memoryDismissed = true;
				}}
			/>
		{:else if activeRightPanel === "branches"}
			<aside class="panel sc-side-panel" aria-label={$_("scene.branchTree.panelAria")}>
				<header class="panel-head">
					<span class="panel-heading">{$_("scene.branchTree.title")}</span>
					<IconButton
						label={$_("scene.branchTree.closeAria")}
						size="sm"
						onclick={() => {
							rightPanel = null;
							memoryDismissed = true;
						}}
					>
						<X />
					</IconButton>
				</header>
				<BranchTree
					tree={store.branchTree}
					loading={store.branchesLoading}
					activeStoryId={activeStory.id}
					activeLastSeq={store.events.at(-1)?.seq ?? 0}
					stories={store.stories}
					onopen={(id) => void store.selectStory(id)}
				/>
			</aside>
		{:else if activeRightPanel === "bookmarks"}
			<aside class="panel sc-side-panel" aria-label={$_("scene.bookmarks.panelAria")}>
				<header class="panel-head">
					<span class="panel-heading">
						{$_("scene.bookmarks.title")}
						{#if store.bookmarks.length > 0}
							<span class="panel-count">{$_("scene.bookmarks.count", { values: { count: store.bookmarks.length } })}</span>
						{/if}
					</span>
					<IconButton
						label={$_("scene.bookmarks.closeAria")}
						size="sm"
						onclick={() => {
							rightPanel = null;
							memoryDismissed = true;
						}}
					>
						<X />
					</IconButton>
				</header>
				<BookmarkList
					bookmarks={store.bookmarks}
					events={store.events}
					loading={store.bookmarksLoading}
					onjump={(seq) => void jumpTo(seq)}
					oneditnote={handleEditBookmarkNote}
					onremove={handleRemoveBookmark}
				/>
			</aside>
		{/if}
	{/if}
</div>

<NewStoryDialog
	open={newStoryOpen}
	loading={newStoryLoading}
	options={storyOptions}
	onclose={() => (newStoryOpen = false)}
	onsubmit={handleCreateStory}
	{onOpenSettings}
/>

<SentPromptDialog
	open={previewOpen}
	loading={previewLoading}
	prompt={previewData}
	onclose={() => (previewOpen = false)}
/>

<SplitChapterDialog
	open={splitSeq !== null}
	seq={splitSeq}
	initialTitle={splitInitialTitle}
	saving={splitSaving}
	onclose={() => (splitSeq = null)}
	onsubmit={handleSplitChapter}
/>

<UsedMemoryDialog
	open={usedMemorySeq !== null}
	seq={usedMemorySeq}
	loading={usedMemoryLoading}
	rows={usedMemoryRows}
	error={usedMemoryError}
	onjump={(seq) => void jumpTo(seq)}
	onclose={() => (usedMemorySeq = null)}
/>

{#if !embedded}
	<Toasts />
{/if}

<style>
	.chat {
		display: grid;
		grid-template-columns: 280px minmax(0, 1fr) var(--panel-width);
		grid-template-rows: minmax(0, 1fr);
		height: 100%;
	}
	.chat.no-list {
		grid-template-columns: minmax(0, 1fr) var(--panel-width);
	}
	.chat.no-panel {
		grid-template-columns: 280px minmax(0, 1fr);
	}
	.chat.no-list.no-panel {
		grid-template-columns: minmax(0, 1fr);
	}
	.panel {
		display: flex;
		flex-direction: column;
		min-width: 0;
		min-height: 0;
		border-left: 1px solid var(--border);
		background: var(--bg);
		color: var(--text);
	}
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
	.reader {
		display: flex;
		flex-direction: column;
		min-width: 0;
		min-height: 0;
		background: var(--surface);
		position: relative;
	}
	.scene-head {
		display: flex;
		align-items: center;
		justify-content: space-between;
		gap: var(--space-2);
		min-height: 44px;
		padding: var(--space-2) var(--space-4);
		border-bottom: 1px solid var(--border);
		background: var(--surface);
	}
	.scene-head-left {
		display: flex;
		align-items: center;
		gap: var(--space-2);
		min-width: 0;
	}
	.scene-head-right {
		display: flex;
		align-items: center;
		gap: var(--space-2);
		flex: none;
	}
	.scene-title {
		margin: 0;
		font-size: var(--text-sm);
		font-weight: 600;
		color: var(--text);
		white-space: nowrap;
		overflow: hidden;
		text-overflow: ellipsis;
	}
	.scroll {
		flex: 1;
		overflow: auto;
		position: relative;
		z-index: 1;
	}
	.text {
		max-width: var(--page-reading);
		margin: 0 auto;
		padding: var(--space-6) var(--space-6) var(--space-10);
		font-size: 15.5px;
		line-height: 1.85;
		display: flex;
		flex-direction: column;
		gap: var(--space-2);
	}
	.empty {
		padding: var(--space-10) 0;
		text-align: center;
		color: var(--text-faint);
	}
	.block {
		margin: 0 calc(var(--space-3) * -1);
		padding: var(--space-2) var(--space-3);
		border-radius: var(--radius-md);
	}
	.sc-msg-draft {
		background: var(--surface-2);
		border: 1px dashed var(--border-strong);
	}
	.sc-msg-draft.is-error {
		border-color: color-mix(in oklab, var(--danger) 40%, var(--border));
	}
	.msg-main {
		min-width: 0;
	}
	.msg-contents {
		display: contents;
	}
	.who {
		display: flex;
		align-items: center;
		flex-wrap: wrap;
		gap: 4px var(--space-2);
		min-height: 28px;
		font-size: var(--text-xs);
		color: var(--text-muted);
		line-height: 1.4;
	}
	.avatar {
		position: relative;
		display: inline-flex;
		align-items: center;
		justify-content: center;
		flex: none;
		width: 24px;
		height: 24px;
		border-radius: 50%;
		background: var(--accent-soft);
		color: var(--accent-text);
		font-size: var(--text-xs);
		font-weight: 700;
		overflow: hidden;
	}
	.who-meta {
		display: inline-flex;
		align-items: baseline;
		flex-wrap: wrap;
		gap: 4px var(--space-2);
		min-width: 0;
		flex: 1;
	}
	.who b {
		white-space: nowrap;
	}
	.stamp {
		color: var(--text-faint);
	}
	.sc-msg-draft.is-error .draft-stamp {
		color: var(--danger);
	}
	.draft-note {
		margin: var(--space-1) 0 0;
		font-size: var(--text-xs);
		color: var(--text-muted);
	}
	.sc-msg-draft.is-error .draft-note {
		color: var(--danger);
	}
	.typing {
		padding: var(--space-2) 0;
	}
	.composer {
		position: relative;
		z-index: 1;
		display: flex;
		flex-direction: column;
		max-width: var(--page-narrow);
		width: 100%;
		margin: 0 auto;
		max-height: min(60dvh, 560px);
		overflow-y: auto;
		overscroll-behavior: contain;
	}
	.write {
		display: flex;
		align-items: flex-end;
		gap: var(--space-2);
		width: 100%;
		padding: var(--space-2) var(--space-4) var(--space-1);
	}
	.composer-note {
		margin: 0;
		padding: 0 var(--space-4) var(--space-3);
		font-size: var(--text-xs);
		color: var(--text-faint);
	}
	.write :global(.textarea),
	.write :global(textarea) {
		flex: 1;
	}
	.write :global(textarea) {
		resize: none;
		border-radius: var(--radius-lg);
	}
</style>
