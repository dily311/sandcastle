<script lang="ts">
	import "$/lib/utils/i18n";
	import { onMount, tick, untrack } from "svelte";
	import { _ } from "svelte-i18n";
	import {
		BookOpen,
		Database,
		FastForward,
		FileSearch,
		Gauge,
		GitBranch,
		ImagePlus,
		Images,
		ListTree,
		PanelLeft,
		Plus,
		RefreshCw,
		Send,
		SlidersHorizontal,
		Square,
		Users,
		X,
	} from "@lucide/svelte";
	import { drops, isImage } from "$/app/drop.svelte";
	import { layout } from "$/app/layout.svelte";
	import { nav } from "$/app/nav.svelte";
	import { panel, type PanelTab } from "$/app/panel.svelte";
	import Sidebar from "$/app/Sidebar.svelte";
	import SidePanel from "$/app/SidePanel.svelte";
	import { theme } from "$/app/theme.svelte";
	import { titlebarMenu } from "$/app/titlebarMenu.svelte";
	import { castStore } from "$/features/character/castStore.svelte";
	import { cgVariants, pickVariants } from "$/features/character/cgVariants";
	import { toBlocks } from "$/features/character/format";
	import { library } from "$/features/character/library.svelte";
	import SplitChapterDialog from "$/features/memory/SplitChapterDialog.svelte";
	import UsedMemoryDialog from "$/features/memory/UsedMemoryDialog.svelte";
	import { memoryStore, type MemoryStore } from "$/features/memory/memoryStore.svelte";
	import type { MemoryTabId, UsedMemoryRow } from "$/features/memory/types";
	import type { BrokenRef, HeldDraft, StoryClock_Serialize as StoryClock } from "$/ipc/bindings";
	import { call, commands } from "$shared/ipc/client";
	import { fileSrc, imageSrc } from "$shared/ipc/file";
	import { appSetting } from "$shared/stores/appSetting.svelte";
	import { toasts } from "$shared/stores/toast.svelte";
	import {
		Avatar,
		Button,
		ContextMenu,
		EmptyState,
		IconButton,
		Textarea,
		Toasts,
		type AvatarFrameShape,
		type MenuItem,
	} from "$shared/ui";
	import ChatPanel from "./ChatPanel.svelte";
	import MessageItem from "./MessageItem.svelte";
	import NewStoryDialog from "./NewStoryDialog.svelte";
	import ReadView from "./ReadView.svelte";
	import RichText from "./RichText.svelte";
	import SelectionMenu from "./SelectionMenu.svelte";
	import SentPromptDialog from "./SentPromptDialog.svelte";
	import TypingIndicator from "./TypingIndicator.svelte";
	import { sceneStore, type SceneStore } from "./sceneStore.svelte";
	import type { CreateStoryInput, DraftStatus, PromptPreview, SceneEvent, StoryOptions } from "./types";

	let {
		store = sceneStore,
		memory = memoryStore,
		memoryEnabled,
		embedded = false,
		onOpenSettings,
		onGoCharacters,
	}: {
		store?: SceneStore;
		memory?: MemoryStore;
		memoryEnabled?: boolean;
		embedded?: boolean;
		onOpenSettings?: () => void;
		onGoCharacters?: () => void;
	} = $props();

	let showList = $state(true);
	const listShown = $derived(!embedded && showList);
	let readMode = $state(false);
	let draft = $state("");
	let composing = false;

	let newStoryHost = $state<string>();
	let newStoryOpen = $state(false);
	let newStoryLoading = $state(false);
	let storyOptions = $state<StoryOptions>({ personas: [], cast: [], presets: [], profiles: [] });

	let previewOpen = $state(false);
	let previewLoading = $state(false);
	let previewData = $state<PromptPreview | null>(null);
	let memoryTab = $state<MemoryTabId>("diary");

	let splitSeq = $state<number | null>(null);
	let splitInitialTitle = $state("");
	let splitSaving = $state(false);

	let usedMemorySeq = $state<number | null>(null);
	let usedMemoryLoading = $state(false);
	let usedMemoryRows = $state<UsedMemoryRow[]>([]);
	let usedMemoryError = $state<string | null>(null);

	let plusMenu = $state<{ x: number; y: number; above: boolean } | null>(null);
	let readerEl: HTMLElement | undefined = $state();
	let illustInput: HTMLInputElement | undefined = $state();
	let addingImage = $state(false);
	let highlightedSeq = $state<number | null>(null);
	let highlightTimer: ReturnType<typeof setTimeout> | undefined;

	const PAGE = 80;
	let shownFrom = $state(-1);
	const start = $derived.by(() => {
		const len = store.events.length;
		return shownFrom < 0 ? Math.max(0, len - PAGE) : Math.min(shownFrom, len);
	});
	const visible = $derived(store.events.slice(start));

	const activeStory = $derived(store.activeStory);
	const activeLive = $derived(store.activeLive);
	const activeDraft = $derived(store.activeDraft);
	const mainCharId = $derived(activeStory?.people?.[0] ?? null);
	const isMemoryOn = $derived(memoryEnabled ?? memory.pluginEnabled);

	const bookmarkedMap = $derived(new Map(store.bookmarks.map((b) => [b.seq, b])));
	const chapterMap = $derived(new Map(memory.chapters.map((c, i) => [c.seq, { num: i + 1, title: c.title }])));
	const memoryPeople = $derived.by(() => {
		if (!activeStory) return [];
		if (activeStory.castActors?.length) return activeStory.castActors;
		return activeStory.people.map((id) => ({ id, name: library.character(id)?.name ?? id }));
	});
	const memoryToday = $derived.by(() => {
		const lastAt = store.events.at(-1)?.at;
		const d = lastAt ? new Date(lastAt) : new Date();
		return Number.isFinite(d.getTime()) ? d.toISOString().slice(0, 10) : new Date().toISOString().slice(0, 10);
	});

	const presenceOptions = $derived.by(() => {
		if (!activeStory) return [];
		const seen = new Map<string, string>();
		for (const actor of activeStory.castActors ?? []) {
			seen.set(actor.id, actor.name);
		}
		for (const id of activeStory.people) {
			if (!seen.has(id)) {
				seen.set(id, library.character(id)?.name ?? id);
			}
		}
		const roomCast = castStore.byStory[activeStory.id];
		if (roomCast) {
			for (const member of roomCast) {
				if (member.enabled && !member.offHere && !seen.has(member.id)) {
					seen.set(member.id, member.name);
				}
			}
		}
		for (const id of store.presence) {
			if (!seen.has(id)) {
				seen.set(id, library.character(id)?.name ?? id);
			}
		}
		return [...seen.entries()].map(([id, label]) => ({ id, label }));
	});

	// Right side panel tabs (1.0 order & IDs), registered for Titlebar / SidePanel
	$effect(() => {
		if (readMode || !activeStory) return;
		const tabs: PanelTab[] = [
			{ id: "settings", label: $_("chatView.tabSettings"), icon: SlidersHorizontal },
			{ id: "context", label: $_("chatView.tabContext"), icon: Gauge },
			{ id: "toc", label: $_("chatView.tabToc"), icon: ListTree },
			...(isMemoryOn ? [{ id: "memory", label: $_("chatView.tabMemory"), icon: Database }] : []),
			{ id: "branches", label: $_("chatView.tabBranches"), icon: GitBranch },
			{ id: "assets", label: $_("chatView.tabAssets"), icon: Images },
			{ id: "cast", label: $_("chatView.tabCast"), icon: Users },
		];
		return panel.register(tabs, "settings");
	});

	// Title bar ⋮ menu items (1.0 placement: read mode, prompt preview, branch from last, list toggle)
	$effect(() => {
		return titlebarMenu.register(() => {
			const items: MenuItem[] = [];
			if (!embedded) {
				items.push({
					label: listShown ? $_("scene.closeListAria") : $_("scene.openListAria"),
					icon: PanelLeft,
					onselect: () => (showList = !showList),
				});
			}
			if (activeStory) {
				items.push(
					{
						label: readMode ? $_("chatExtra.readView.toChatMode") : $_("chatView.readModeAria"),
						icon: BookOpen,
						onselect: () => (readMode = !readMode),
					},
					{
						label: $_("scene.previewPrompt.aria"),
						icon: FileSearch,
						onselect: () => void openPreview(),
					},
					{
						label: $_("settings.chrome.branchFromLast"),
						icon: GitBranch,
						disabled: !lastEvent,
						onselect: () => {
							if (lastEvent) void handleFork(lastEvent.seq);
						},
					},
				);
			}
			return items;
		});
	});

	const showAvatars = $derived(theme.chat.showAvatars);
	const messageStyle = $derived(theme.chat.messageStyle ?? "document");

	function toFrameShape(raw: string | null | undefined): AvatarFrameShape {
		if (raw === "none" || raw === "circle" || raw === "square" || raw === "rect" || raw === "custom") return raw;
		return "circle";
	}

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

	const imageVariants = $derived(
		mainCharId
			? cgVariants(
					(library.images[mainCharId] ?? []).map((i) => ({ key: i.key, src: imageSrc(i) ?? null, folder: i.folder })),
					false,
					library.assetVersion[mainCharId] ?? null,
				)
			: {},
	);
	const liveImages = $derived(pickVariants(imageVariants, "live"));
	const liveBlocks = $derived(
		activeLive?.kind === "send" && activeLive.body ? toBlocks(activeLive.body) : [],
	);

	const lastEvent = $derived(store.events.at(-1) ?? null);
	const lastIsAssistant = $derived(lastEvent?.kind === "assistant");

	const plusItems = $derived<MenuItem[]>([
		{
			label: $_("scene.illust.insertLabel"),
			icon: ImagePlus,
			disabled: !activeStory || store.streaming || addingImage,
			onselect: () => illustInput?.click(),
		},
		{
			label: $_("chatView.continueMenu"),
			icon: FastForward,
			separator: true,
			disabled: !lastIsAssistant || store.streaming,
			onselect: () => {
				if (lastEvent && lastEvent.kind === "assistant") void store.continueLast(lastEvent.seq);
			},
		},
		{
			label: $_("chatView.regenLastMenu"),
			icon: RefreshCw,
			disabled: !lastIsAssistant || store.streaming,
			onselect: () => {
				if (lastEvent && lastEvent.kind === "assistant") void store.regenerate(lastEvent.seq);
			},
		},
	]);

	let scroller: HTMLDivElement | undefined = $state();
	let storyClock = $state<StoryClock | null>(null);
	let resolvingGap = $state(false);
	let brokenRefs = $state<BrokenRef[]>([]);
	let heldDrafts = $state<HeldDraft[]>([]);
	let heldBusyId = $state<string | null>(null);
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

	$effect(() => {
		const storyId = store.activeStoryId;
		const cid = mainCharId;
		if (!storyId) return;
		untrack(() => {
			if (cid && !library.images[cid]) {
				void library.loadImages(cid).catch(() => {});
			}
			if (theme.chat.showMultiCharAvatars) {
				castStore.ensure(storyId, cid);
			}
		});
	});

	$effect(() => {
		const storyId = store.activeStoryId;
		if (!readMode && panel.open && panel.tab === "branches" && storyId) {
			void store.loadBranches(storyId);
		}
	});

	$effect(() => {
		const storyId = store.activeStoryId;
		if (storyId && isMemoryOn) void memory.loadChapters(storyId);
		else memory.chapters = [];
	});

	$effect(() => {
		const storyId = store.activeStoryId;
		if (panel.open && panel.tab === "cast" && storyId) {
			castStore.ensure(storyId, mainCharId);
		}
	});

	$effect(() => {
		const storyId = store.activeStoryId;
		shownFrom = -1;
		highlightedSeq = null;
		readMode = false;
		stick = true;
		storyClock = null;
		brokenRefs = [];
		heldDrafts = [];
		if (storyId) {
			void call(commands.getStoryClock(storyId), { silent: true })
				.then((clock) => {
					if (store.activeStoryId === storyId) storyClock = clock;
				})
				.catch(() => {});
			void call(commands.getBrokenRefs(storyId), { silent: true })
				.then((refs) => {
					if (store.activeStoryId === storyId && Array.isArray(refs)) brokenRefs = refs;
				})
				.catch(() => {});
			void loadHeldDrafts(storyId);
		}
		void scrollToEnd(true);
	});

	async function loadHeldDrafts(storyId: string) {
		const list = await call(commands.listHeldDrafts(storyId), { silent: true }).catch(() => null);
		if (store.activeStoryId === storyId && Array.isArray(list)) {
			heldDrafts = list;
		}
	}

	let wasStreamingForHeld = false;
	$effect(() => {
		const streamingNow = store.streaming;
		const storyId = store.activeStoryId;
		if (wasStreamingForHeld && !streamingNow && storyId) {
			untrack(() => {
				void loadHeldDrafts(storyId);
			});
		}
		wasStreamingForHeld = streamingNow;
	});

	async function handleCommitHeld(taskId: string) {
		const storyId = store.activeStoryId;
		if (!storyId || heldBusyId) return;
		heldBusyId = taskId;
		try {
			await call(commands.commitHeldDraft(taskId));
			heldDrafts = heldDrafts.filter((d) => d.id !== taskId);
			await store.load();
		} finally {
			heldBusyId = null;
		}
	}

	async function handleDiscardHeld(taskId: string) {
		if (heldBusyId) return;
		heldBusyId = taskId;
		try {
			await call(commands.discardHeldDraft(taskId));
			heldDrafts = heldDrafts.filter((d) => d.id !== taskId);
		} finally {
			heldBusyId = null;
		}
	}

	async function resolveClockGap(keepElapsed: boolean) {
		const storyId = store.activeStoryId;
		if (!storyId || resolvingGap) return;
		resolvingGap = true;
		try {
			storyClock = await call(commands.resolveStoryClockGap(storyId, keepElapsed), { silent: true });
		} finally {
			resolvingGap = false;
		}
	}

	$effect(() => {
		void store.events.length;
		void activeLive?.body;
		void Boolean(activeLive);
		void Boolean(activeDraft);
		void scrollToEnd();
	});

	async function showEarlier(target = Math.max(0, start - PAGE)) {
		if (!scroller) return;
		if (start > 0) {
			const before = scroller.scrollHeight - scroller.scrollTop;
			shownFrom = Math.max(0, target);
			await tick();
			if (scroller) scroller.scrollTop = scroller.scrollHeight - before;
			return;
		}
		if (store.hasMore && !store.loadingOlder) {
			const before = scroller.scrollHeight - scroller.scrollTop;
			const added = await store.loadOlderEvents(PAGE);
			if (added > 0) {
				shownFrom = 0;
				await tick();
				if (scroller) scroller.scrollTop = scroller.scrollHeight - before;
			}
		}
	}

	function onscroll() {
		if (!scroller) return;
		const nearBottom = scroller.scrollHeight - scroller.scrollTop - scroller.clientHeight < 80;
		stick = nearBottom;
		if (scroller.scrollTop < 300 && (start > 0 || store.hasMore)) void showEarlier();
	}

	async function scrollToEnd(force = false) {
		await tick();
		if (scroller && (force || stick)) {
			scroller.scrollTop = scroller.scrollHeight;
		}
	}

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
		if (appSetting.sendOnEnter || e.ctrlKey || e.metaKey) {
			e.preventDefault();
			send();
		}
	}

	function openPlus(e: MouseEvent) {
		const r = (e.currentTarget as HTMLElement).getBoundingClientRect();
		plusMenu = { x: r.left, y: r.top - 8, above: true };
	}

	async function openNewStory(host?: string) {
		newStoryHost = host;
		if (onGoCharacters) {
			onGoCharacters();
			return;
		}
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

	const fallbackNewStoryChar = $derived.by(() => {
		if (newStoryHost) {
			const chosen = storyOptions.cast.find((c) => c.id === newStoryHost);
			if (chosen) return chosen;
		}
		if (activeStory?.castActors?.[0]) return activeStory.castActors[0];
		if (mainCharId) return { id: mainCharId, name: library.character(mainCharId)?.name ?? mainCharId };
		if (storyOptions.cast[0]) return storyOptions.cast[0];
		return null;
	});

	async function handleCreateStory(input: CreateStoryInput) {
		await store.createStory(input);
		newStoryOpen = false;
	}

	async function handleDeleteActiveStory() {
		if (!activeStory) return;
		const id = activeStory.id;
		await store.deleteStory(id);
		if (embedded && nav.current.page === "scene" && nav.current.storyId === id) {
			void nav.replace({ page: "scene", storyId: store.activeStoryId ?? undefined });
		}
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

	async function handleSetPresence(ids: string[]) {
		try {
			await store.setPresence(ids);
		} catch {
			// toast handled by IPC client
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
			panel.show("memory");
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

	async function insertIllustFiles(files: File[]) {
		if (!files.length || !activeStory || store.streaming || addingImage) return;
		addingImage = true;
		let addedAny = false;
		try {
			for (const file of files) {
				const bytes = await readFileBytes(file);
				const added = await store.addImage(file.name, bytes);
				if (added) addedAny = true;
			}
			if (addedAny) {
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

	async function handlePickIllust(e: Event & { currentTarget: HTMLInputElement }) {
		const input = e.currentTarget;
		const file = input.files?.[0];
		input.value = "";
		if (file) await insertIllustFiles([file]);
	}

	$effect(() => {
		if (!activeStory) return;
		return drops.register({
			priority: 1,
			zone: () => readerEl,
			label: $_("scene.illust.insertLabel"),
			hint: $_("charEditor.dropAvatarHint"),
			accept: isImage,
			ondrop: (files) => insertIllustFiles(files),
		});
	});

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

	async function handleSelectionBookmark(seq: number, text: string) {
		try {
			await store.addBookmark(seq, text);
			toasts.show({ tone: "success", message: $_("scene.bookmarks.addedToast") });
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
		if (layout.narrow && panel.open) panel.toggle();
		const at = store.events.findIndex((e) => e.seq === seq);
		if (at >= 0 && at < start) {
			shownFrom = Math.max(0, at - 5);
			await tick();
		}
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

{#if readMode && activeStory}
	<ReadView
		{store}
		{memory}
		{embedded}
		onExitReadMode={() => (readMode = false)}
	/>
{:else}
	<div
		class="chat sc-chat"
		class:no-list={!listShown || layout.narrow}
		class:no-panel={!panel.open || !activeStory || layout.narrow}
	>
		{#if listShown}
			<Sidebar
				stories={store.stories}
				activeStoryId={store.activeStoryId}
				ariaLabel={$_("scene.storyListAria")}
				showNav={false}
				showBottom={false}
				onopen={(id) => void store.selectStory(id)}
				oncreate={(id) => void openNewStory(id)}
				onrename={(id, title) => void store.renameStory(id, title)}
				onpin={(id, pinned) => void store.pinStory(id, pinned)}
				ondelete={(id) => void store.deleteStory(id)}
				onclose={() => (showList = false)}
			/>
		{/if}

		<section class="reader" bind:this={readerEl}>
			{#if heldDrafts.length > 0}
				{#each heldDrafts as held (held.id)}
					<div class="clock-gap-banner" role="status">
						<span class="clock-gap-text">
							이전 맥락 초안 ({held.heldReason}): {held.draft.slice(0, 80)}
						</span>
						<div class="clock-gap-actions">
							<Button size="sm" variant="primary" disabled={heldBusyId === held.id} onclick={() => void handleCommitHeld(held.id)}>
								그래도 넣기
							</Button>
							<Button size="sm" variant="ghost" disabled={heldBusyId === held.id} onclick={() => void handleDiscardHeld(held.id)}>
								버리기
							</Button>
						</div>
					</div>
				{/each}
			{/if}
			{#if brokenRefs.length > 0}
				<div class="clock-gap-banner" role="status">
					<span class="clock-gap-text">
						지워진 {brokenRefs.map((b) => (b.kind === "preset" ? "프리셋" : "프로필")).join("·")} 대신 기본값을 사용 중입니다.
					</span>
				</div>
			{/if}
			{#if storyClock?.gap}
				<div class="clock-gap-banner" role="status">
					<span class="clock-gap-text">
						{storyClock.gap.awayHours}시간이 지났어요. 지금 시각으로 이어갈까요?
					</span>
					<div class="clock-gap-actions">
						<Button size="sm" variant="primary" disabled={resolvingGap} onclick={() => void resolveClockGap(true)}>
							그대로 진행
						</Button>
						<Button size="sm" variant="ghost" disabled={resolvingGap} onclick={() => void resolveClockGap(false)}>
							직전 시각에서 이어가기
						</Button>
					</div>
				</div>
			{/if}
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
						{#if start > 0}
							<button type="button" class="earlier" onclick={() => void showEarlier()}>
								{$_("chatView.showEarlier", { values: { count: Math.min(PAGE, start) } })}
								<small>{$_("chatView.earlierRemaining", { values: { count: start } })}</small>
							</button>
						{/if}
						{#each visible as event, j (`${event.story}:${event.seq}`)}
							{@const ch = chapterMap.get(event.seq)}
							{#if ch}
								<h2 class="chapter sc-chapter" id="chapter-{event.seq}">
									<span>{$_("chatView.chapterNum", { values: { num: ch.num } })}</span>{ch.title}
								</h2>
							{/if}
							<MessageItem
								{event}
								avatar={avatarOf(event)}
								avatarFit={ownerOf(event)?.avatarFit}
								avatarColor={ownerOf(event)?.color ?? null}
								{mainCharId}
								images={pickVariants(imageVariants, `${event.story}:${event.seq}`)}
								isLast={start + j === store.events.length - 1}
								live={activeLive && activeLive.kind !== "send" && activeLive.targetSeq === event.seq ? activeLive : null}
								busy={store.streaming}
								choosing={store.choosing}
								bookmarked={bookmarkedMap.has(event.seq)}
								bookmark={bookmarkedMap.get(event.seq) ?? null}
								jumped={highlightedSeq === event.seq}
								onchoose={(seq, index) => void store.chooseCandidate(seq, index)}
								onswipegenerate={(seq) => void store.swipeGenerate(seq)}
								onregenerate={(seq) => void store.regenerate(seq)}
								oncontinue={(seq) => void store.continueLast(seq)}
								onedit={(seq, content) => store.editMessage(seq, content)}
								ondelete={(seq) => store.deleteMessage(seq)}
								onhide={(seq, hidden) => store.setMessageHidden(seq, hidden)}
								onfork={(seq) => void handleFork(seq)}
								onbookmark={(seq) => void handleToggleBookmark(seq)}
								onprompt={() => void openPreview()}
								onsplitchapter={isMemoryOn ? (seq) => openSplitChapter(seq) : undefined}
								onusedmemory={isMemoryOn ? (seq) => void openUsedMemory(seq) : undefined}
							/>
						{/each}

						{#if activeLive && activeLive.kind === "send"}
							{@const liveChar = library.character(activeLive.actor.id ?? mainCharId)}
							{@const liveCharShape = toFrameShape(theme.chat.charAvatarFrame)}
							{@const liveCharGutter = (messageStyle === "bubble" || messageStyle === "messenger") && showAvatars && liveCharShape !== "none"}
							{@const liveGutterSize = layout.narrow ? 36 : 42}
							<div
								class="block ai sc-msg sc-msg-ai sc-msg-live"
								class:style-bubble={messageStyle === "bubble"}
								class:style-messenger={messageStyle === "messenger"}
							>
								{#if liveCharGutter}
									<div class="msg-gutter">
										<Avatar
											name={activeLive.actor.name}
											src={fileSrc(liveChar?.avatar)}
											fit={liveChar?.avatarFit}
											color={liveChar?.color}
											shape={liveCharShape}
											frameSrc={liveCharShape === "custom" ? fileSrc(theme.chat.charAvatarFrameImage) : null}
											size={liveGutterSize}
										/>
										<span class="no sc-msg-no">#{store.events.length + 1}</span>
									</div>
								{/if}
								<div
									class="msg-main"
									class:msg-bubble-col={messageStyle === "bubble"}
									class:msg-body={messageStyle === "messenger"}
								>
									<div class="who sc-msg-head">
										<b class="sc-msg-name">{activeLive.actor.name}</b>
										<span class="stamp">{$_("scene.generatingStamp")}</span>
									</div>
									<div class:msg-card={messageStyle === "bubble"} class:msg-contents={messageStyle !== "bubble"}>
										{#if liveBlocks.length}
											<RichText blocks={liveBlocks} images={liveImages} />
										{:else}
											<div class="typing"><TypingIndicator name={activeLive.actor.name} /></div>
										{/if}
									</div>
								</div>
							</div>
						{/if}

						{#if activeDraft && !activeLive}
							<div
								class="block ai sc-msg sc-msg-ai sc-msg-draft"
								class:is-error={activeDraft.status === "failed" || activeDraft.status === "denied"}
								role={activeDraft.status === "failed" || activeDraft.status === "denied" ? "alert" : "status"}
							>
								<div class="msg-main">
									<div class="who sc-msg-head">
										<b class="sc-msg-name">{activeDraft.actor.name}</b>
										<span class="stamp draft-stamp">{draftStamp(activeDraft.status)}</span>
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

			<div class="composer sc-composer" class:chrome-hidden={layout.narrow && layout.chromeHidden && !draft.trim()}>
				<form
					class="write"
					onsubmit={(e) => {
						e.preventDefault();
						send();
					}}
				>
					<IconButton
						label={$_("chatView.plusMenuAria")}
						onclick={openPlus}
						disabled={!activeStory || store.streaming}
					>
						<Plus />
					</IconButton>
					<Textarea
						class="sc-input"
						bind:value={draft}
						rows={1}
						autosize
						maxRows={8}
						placeholder={!layout.desktop
							? $_("chatView.inputPlaceholderMobile")
							: appSetting.sendOnEnter
								? $_("chatView.inputPlaceholderEnter")
								: $_("chatView.inputPlaceholderCtrlEnter")}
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
				<input
					bind:this={illustInput}
					type="file"
					accept="image/png,image/jpeg,image/webp,image/gif"
					hidden
					onchange={handlePickIllust}
				/>
			</div>
			<ContextMenu
				at={plusMenu}
				label={$_("chatView.plusMenuAria")}
				items={plusItems}
				onclose={() => (plusMenu = null)}
			/>
		</section>

		{#if panel.open && activeStory}
			<SidePanel label={$_("chatView.sidePanelAria")} inlineTabs={!embedded}>
				{#key activeStory.id}
					<ChatPanel
						onopenstory={openBranch}
						story={activeStory}
						{store}
						{memory}
						memoryEnabled={isMemoryOn}
						{memoryPeople}
						{memoryToday}
						bind:memoryTab
						{presenceOptions}
						draftText={draft}
						onjump={(seq) => void jumpTo(seq)}
						oneditbookmark={handleEditBookmarkNote}
						onremovebookmark={handleRemoveBookmark}
						onsetpresence={handleSetPresence}
						oncastchange={() => void store.loadPresence(activeStory.id)}
						onpreviewprompt={openPreview}
						ondeletestory={handleDeleteActiveStory}
					/>
				{/key}
			</SidePanel>
		{/if}

		<SelectionMenu {scroller} onbookmark={handleSelectionBookmark} />
	</div>
{/if}

<NewStoryDialog
	open={newStoryOpen}
	loading={newStoryLoading}
	character={fallbackNewStoryChar}
	personas={storyOptions.personas}
	defaultPersonaId={library.defaultPersonaId ?? storyOptions.personas[0]?.id ?? null}
	defaultPresetId={appSetting.value?.selectedPreset || storyOptions.presets[0]?.id || null}
	defaultProfileId={storyOptions.profiles.find((p) => p.isDefault)?.id ?? storyOptions.profiles[0]?.id ?? null}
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
	storyId={activeStory?.id ?? ""}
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
	.reader {
		display: flex;
		flex-direction: column;
		min-width: 0;
		min-height: 0;
		background: var(--surface);
		position: relative;
	}
	.clock-gap-banner {
		display: flex;
		align-items: center;
		justify-content: space-between;
		gap: var(--space-3);
		padding: var(--space-2) var(--space-4);
		background: var(--surface-2);
		border-bottom: 1px solid var(--border);
		font-size: var(--text-sm);
		color: var(--text);
	}
	.clock-gap-text {
		flex: 1;
	}
	.clock-gap-actions {
		display: flex;
		align-items: center;
		gap: var(--space-2);
		flex-shrink: 0;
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
		color: var(--accent-text);
		letter-spacing: 0.2em;
		font-weight: 700;
	}
	.block {
		margin: 0 calc(var(--space-3) * -1);
		padding: var(--space-2) var(--space-3);
		border-radius: var(--radius-md);
	}
	.block p {
		white-space: pre-wrap;
	}
	.block.sc-msg-draft {
		border: 1px dashed var(--border);
		background: var(--surface-2);
	}
	.block.sc-msg-draft.is-error {
		border-color: var(--danger);
	}
	.draft-stamp {
		color: var(--text-muted);
	}
	.draft-note {
		margin: var(--space-1) 0 0;
		font-size: var(--text-xs);
		color: var(--text-faint);
	}
	.block.sc-msg-draft.is-error .draft-note,
	.block.sc-msg-draft.is-error .draft-stamp {
		color: var(--danger);
	}
	.msg-main {
		min-width: 0;
	}
	.msg-contents {
		display: contents;
	}
	.msg-gutter {
		display: flex;
		flex-direction: column;
		align-items: center;
		gap: 6px;
		flex: none;
		padding-top: 2px;
	}
	.msg-gutter .no {
		display: inline-flex;
		align-items: center;
		justify-content: center;
		padding: 1px 7px;
		border-radius: var(--radius-full, 999px);
		background: color-mix(in oklab, var(--text) 6%, transparent);
		color: var(--text-muted);
		font-size: 11px;
		line-height: 1.4;
		font-weight: 500;
	}
	.block.style-bubble {
		display: flex;
		align-items: flex-start;
		gap: var(--space-3);
		width: 100%;
		margin: 0;
		padding: 0;
		border: none;
		border-radius: 0;
		background: transparent;
	}
	.block.style-bubble .msg-bubble-col {
		flex: 1;
		min-width: 0;
		display: flex;
		flex-direction: column;
		gap: 6px;
	}
	.block.style-bubble .msg-card {
		width: 100%;
		min-width: 0;
		padding: var(--space-3) var(--space-4);
		border: 1px solid var(--border);
		border-radius: 4px var(--radius-lg) var(--radius-lg) var(--radius-lg);
		background: var(--surface);
		box-shadow: var(--shadow-sm);
	}
	.block.style-messenger {
		display: flex;
		flex-direction: row;
		align-items: flex-start;
		gap: var(--space-3);
		width: 100%;
		margin: 0;
		padding: var(--space-1) 0;
		border: none;
		border-radius: 0;
		background: transparent;
	}
	.block.style-messenger .msg-body {
		flex: 1;
		min-width: 0;
		display: flex;
		flex-direction: column;
		gap: 6px;
		align-items: flex-start;
	}
	.block.style-messenger :global(.md) {
		display: flex;
		flex-direction: column;
		align-items: flex-start;
		gap: 6px;
		width: 100%;
	}
	.block.style-messenger :global(.md > *),
	.block.style-messenger :global(.ui-html),
	.block.style-messenger :global(.html),
	.block.style-messenger :global(.illust),
	.block.style-messenger :global(.cg) {
		max-width: min(86%, 600px);
	}
	.block.style-messenger :global(.cg) {
		margin: inherit;
	}
	.block.style-messenger :global(.md > p) {
		display: inline-block;
		width: fit-content;
		max-width: min(86%, 600px);
		margin: 0;
		padding: 8px 14px;
		border: 1px solid var(--border);
		border-radius: 4px 16px 16px 16px;
		background: var(--surface-2);
	}
	.block.style-messenger :global(.md > p + p) {
		margin-top: 0;
		border-radius: 16px;
	}
	.who {
		display: flex;
		align-items: baseline;
		gap: var(--space-2);
		min-height: 28px;
		font-size: var(--text-xs);
		color: var(--text-muted);
		line-height: 1.4;
	}
	.no,
	.stamp {
		color: var(--text-faint);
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
		transition: max-height 180ms ease, opacity 150ms ease, padding 180ms ease, border-color 150ms ease;
	}
	.composer.chrome-hidden {
		max-height: 0;
		opacity: 0;
		padding-top: 0;
		padding-bottom: 0;
		border-top-color: transparent;
		overflow: hidden;
		pointer-events: none;
	}
	.write {
		display: flex;
		align-items: flex-end;
		gap: var(--space-2);
		width: 100%;
		padding: var(--space-2) var(--space-4) var(--space-4);
	}
	.write :global(.textarea),
	.write :global(textarea) {
		flex: 1;
	}
	.write :global(textarea) {
		resize: none;
		border-radius: var(--radius-lg);
	}
	:global(:root[data-bg-image]) .reader {
		background: transparent;
		isolation: isolate;
	}
	:global(:root[data-bg-image]) .text {
		min-height: 100%;
		background: transparent;
	}
	:global(:root[data-bg-image]) .scroll,
	:global(:root[data-bg-image]) .composer {
		position: relative;
		z-index: 1;
	}
	:global(:root[data-bg-image]) .earlier {
		background: color-mix(in oklab, var(--bg-solid, var(--bg)) 62%, transparent);
		border-color: color-mix(in oklab, var(--text) 16%, transparent);
		backdrop-filter: blur(10px);
		-webkit-backdrop-filter: blur(10px);
	}
	:global(:root[data-bg-image]) .write :global(textarea) {
		background: color-mix(in oklab, var(--bg-solid, var(--bg)) 66%, transparent);
		border-color: color-mix(in oklab, var(--text) 18%, transparent);
		backdrop-filter: blur(14px);
		-webkit-backdrop-filter: blur(14px);
		box-shadow: 0 4px 24px rgb(0 0 0 / 0.16);
	}
	:global(:root[data-bg-image]) .write :global(textarea:focus) {
		background: color-mix(in oklab, var(--bg-solid, var(--bg)) 78%, transparent);
		border-color: var(--accent);
	}
	:global(:root[data-bg-image]) .write > :global(.icon-btn:not(.solid)) {
		background: color-mix(in oklab, var(--bg-solid, var(--bg)) 54%, transparent);
		border: 1px solid color-mix(in oklab, var(--text) 14%, transparent);
		backdrop-filter: blur(10px);
		-webkit-backdrop-filter: blur(10px);
	}
</style>
