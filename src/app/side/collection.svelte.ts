import type {
	EpubAndroidRecoveryV1_Serialize as EpubAndroidRecovery,
	EpubCoverCandidateV1_Serialize as EpubCoverCandidate,
	EpubPreviewEntryV1 as EpubPreviewEntry,
	EpubPreviewV1_Serialize as EpubPreview,
	EpubProgressV1 as EpubProgress,
	StoryRecordV1_Serialize as Story,
} from "$/lib/bindings";
import type { TaskTransport } from "$/lib/ipc/transport";
import { codeOf, explain } from "$/i18n/errors";
import { t } from "$/i18n/index.svelte";
import { showError, showInfo } from "$/ui/notices.svelte";
import type { Fence } from "../state.svelte";

export type ChaptersView = "all" | "branch" | "mark";
export type PicturesScope = "all" | "story" | "people";

export interface ChaptersSnapshot {
	storyId: string;
	personaEpoch: number;
	scrollTop: number;
	openChapters: string[];
	chapterCounts: Record<string, number>;
	foundCount: number;
	only: ChaptersView;
	query: string;
	chapterFilter: string | null;
}

export interface PicturesSnapshot {
	storyId: string;
	personaEpoch: number;
	scrollTop: number;
	loadedCount: number;
	filter: PicturesScope;
	chapterFilter: string | null;
}

export interface BookmarkChapterNotice {
	chapterSeq: string;
	chapterTitle: string;
	entryCount: number;
}

export interface EpubOutcomeNotice {
	kind: "info" | "warn" | "error";
	text: string;
}

export interface OpenEpubOptions {
	chapterSeq?: string | null;
	coverSha256?: string | null;
	fromBookmark?: { chapterTitle: string; entryCount: number } | null;
}

interface CollectionDeps {
	fence: () => Fence;
	personaEpoch: () => number;
	story: (id: string) => Story | undefined;
}

export function formatEpubBytes(raw: string): string {
	const bytes = Number(raw);
	if (!Number.isFinite(bytes) || bytes < 1024) return `${Math.max(0, Math.round(bytes || 0))} B`;
	if (bytes < 1024 * 1024) return `${(bytes / 1024).toFixed(1)} KB`;
	return `${(bytes / (1024 * 1024)).toFixed(2)} MB`;
}

/**
 * Shared Story Collection & EPUB 3 Export state.
 * Preserves chapter filters across Bookmarks <-> Pictures switches, restores scroll/page state
 * after "원문으로 이동", resets selections on story/branch switches, and drives the global EPUB dialog.
 */
export function createCollection(transport: TaskTransport, deps: CollectionDeps) {
	const { commands } = transport;

	let activeStoryId = $state<string | null>(null);
	let chapterFilter = $state<string | null>(null);
	let chaptersView = $state<ChaptersView>("all");
	let picturesScope = $state<PicturesScope>("all");
	let chaptersSnapshot = $state.raw<ChaptersSnapshot | null>(null);
	let picturesSnapshot = $state.raw<PicturesSnapshot | null>(null);
	let bookmarkNotice = $state.raw<BookmarkChapterNotice | null>(null);

	// Global EPUB dialog state
	let dialogOpen = $state(false);
	let epubStoryId = $state<string | null>(null);
	let selectedChapterSeqs = $state.raw<string[] | null>(null);
	let includeIllustrations = $state(false);
	let coverSha256 = $state<string | null>(null);
	let title = $state("");
	let author = $state("");
	let previewedTitle = "";
	let previewedAuthor = "";
	let preview = $state.raw<EpubPreview | null>(null);
	let loadingPreview = $state(false);
	let covers = $state.raw<EpubCoverCandidate[]>([]);
	let coversNext = $state<number | null>(null);
	let coversTotal = $state(0);
	let loadingCovers = $state(false);
	let entries = $state.raw<EpubPreviewEntry[]>([]);
	let entriesNext = $state<string | null>(null);
	let entriesTotal = $state(0);
	let loadingEntries = $state(false);
	let acknowledgedBroken = $state.raw<Set<string>>(new Set());
	let acknowledgedConverted = $state.raw<Set<string>>(new Set());
	let exporting = $state(false);
	let cancelling = $state(false);
	let progress = $state.raw<EpubProgress | null>(null);
	let outcomeNotice = $state.raw<EpubOutcomeNotice | null>(null);
	let androidRecovery = $state.raw<EpubAndroidRecovery | null>(null);
	let ackingRecovery = $state(false);

	let previewGen = 0;

	function resetEpubState() {
		previewGen++;
		selectedChapterSeqs = null;
		includeIllustrations = false;
		coverSha256 = null;
		title = "";
		author = "";
		previewedTitle = "";
		previewedAuthor = "";
		preview = null;
		loadingPreview = false;
		covers = [];
		coversNext = null;
		coversTotal = 0;
		loadingCovers = false;
		entries = [];
		entriesNext = null;
		entriesTotal = 0;
		loadingEntries = false;
		acknowledgedBroken = new Set();
		acknowledgedConverted = new Set();
		bookmarkNotice = null;
		outcomeNotice = null;
		progress = null;
		cancelling = false;
	}

	/** Resets active collection filters, EPUB selections, and stale previews on story or branch switches. */
	function syncStory(storyId: string | null) {
		if (storyId === activeStoryId) return;
		activeStoryId = storyId;
		chapterFilter = null;
		chaptersView = "all";
		picturesScope = "all";
		chaptersSnapshot = null;
		picturesSnapshot = null;
		if (epubStoryId !== storyId) {
			resetEpubState();
			epubStoryId = storyId;
			if (!exporting) dialogOpen = false;
		}
	}

	/** Called on persona switch, visibility epoch change, or restore generation change. */
	function turnOver() {
		chapterFilter = null;
		chaptersSnapshot = null;
		picturesSnapshot = null;
		resetEpubState();
		if (!exporting) dialogOpen = false;
	}

	const allBrokenAcknowledged = $derived(
		preview ? preview.brokenImages.every(img => acknowledgedBroken.has(img.sha256)) : true,
	);
	const allConvertedAcknowledged = $derived(
		preview ? preview.convertedImages.every(img => acknowledgedConverted.has(img.sha256)) : true,
	);
	const canSave = $derived(
		!transport.remote &&
			preview !== null &&
			preview.canExport &&
			preview.coverStatus !== "broken" &&
			allBrokenAcknowledged &&
			allConvertedAcknowledged &&
			!loadingPreview &&
			!exporting,
	);

	async function checkAndroidRecovery() {
		if (transport.remote) return;
		try {
			androidRecovery = await commands.epubAndroidRecoveryGetV1();
		} catch {
			// Non-fatal: Android recovery banner only appears when recovery is reported.
		}
	}

	async function ackAndroidRecovery() {
		const report = androidRecovery;
		if (!report || ackingRecovery) return;
		ackingRecovery = true;
		try {
			const res = await commands.epubAndroidRecoveryAckV1(report.reportId);
			if (res.ok) androidRecovery = null;
			else if (res.code) outcomeNotice = { kind: "warn", text: t("epub.failed", { code: res.code }) };
		} catch (error) {
			showError(t("error.save"), error);
		} finally {
			ackingRecovery = false;
		}
	}

	async function loadCovers(reset = false) {
		const current = preview;
		if (!current || transport.remote) return;
		const mine = previewGen;
		const sid = epubStoryId;
		const epoch = deps.personaEpoch();
		const cursor = reset ? null : coversNext;
		if (!reset && cursor === null) return;
		loadingCovers = true;
		try {
			const page = await commands.epubPreviewCoversV1(current.previewId, cursor, 12);
			if (mine !== previewGen || epubStoryId !== sid || deps.personaEpoch() !== epoch) return;
			covers = reset ? page.items : [...covers, ...page.items];
			coversNext = page.nextCursor;
			coversTotal = page.total;
		} catch (error) {
			if (mine === previewGen && epubStoryId === sid) showError(t("error.load"), error);
		} finally {
			if (mine === previewGen) loadingCovers = false;
		}
	}

	async function loadEntries(reset = false) {
		const current = preview;
		if (!current || transport.remote) return;
		const mine = previewGen;
		const sid = epubStoryId;
		const epoch = deps.personaEpoch();
		const cursor = reset ? null : entriesNext;
		if (!reset && cursor === null) return;
		loadingEntries = true;
		try {
			const page = await commands.epubPreviewEntriesV1(current.previewId, cursor, 20);
			if (mine !== previewGen || epubStoryId !== sid || deps.personaEpoch() !== epoch) return;
			entries = reset ? page.items : [...entries, ...page.items];
			entriesNext = page.nextCursor;
			entriesTotal = page.total;
		} catch (error) {
			if (mine === previewGen && epubStoryId === sid) showError(t("error.load"), error);
		} finally {
			if (mine === previewGen) loadingEntries = false;
		}
	}

	async function refreshPreview(opts: { keepAcks?: boolean } = {}): Promise<EpubPreview | null> {
		const sid = epubStoryId;
		if (!sid || transport.remote) return null;
		const story = deps.story(sid);
		const mine = ++previewGen;
		const epoch = deps.personaEpoch();
		loadingPreview = true;
		const sentTitle = title.trim();
		const sentAuthor = author.trim();
		try {
			const res = await commands.epubPreviewV1({
				storyId: sid,
				viewerId: story?.personaId ?? null,
				selectedChapterSeqs,
				includeIllustrations,
				coverSha256,
				titleOverride: sentTitle || null,
				authorOverride: sentAuthor || null,
			});
			if (mine !== previewGen || epubStoryId !== sid || deps.personaEpoch() !== epoch) return null;
			preview = res;
			previewedTitle = sentTitle || res.sanitizedTitle;
			previewedAuthor = sentAuthor;
			selectedChapterSeqs = res.chapters.filter(c => c.selected).map(c => c.seq);
			if (!title) title = res.sanitizedTitle;
			if (opts.keepAcks) {
				const brokenSet = new Set(res.brokenImages.map(b => b.sha256));
				const convertedSet = new Set(res.convertedImages.map(c => c.sha256));
				acknowledgedBroken = new Set([...acknowledgedBroken].filter(sha => brokenSet.has(sha)));
				acknowledgedConverted = new Set([...acknowledgedConverted].filter(sha => convertedSet.has(sha)));
			} else {
				acknowledgedBroken = new Set();
				acknowledgedConverted = new Set();
			}
			covers = [];
			coversNext = null;
			coversTotal = 0;
			entries = [];
			entriesNext = null;
			entriesTotal = 0;
			void loadCovers(true);
			void loadEntries(true);
			return res;
		} catch (error) {
			if (mine === previewGen && epubStoryId === sid) {
				showError(t("error.load"), error);
				outcomeNotice = { kind: "error", text: explain(error) };
			}
			return null;
		} finally {
			if (mine === previewGen) loadingPreview = false;
		}
	}

	function openEpub(story: Story, opts: OpenEpubOptions = {}) {
		syncStory(story.id);
		epubStoryId = story.id;
		dialogOpen = true;
		outcomeNotice = null;
		if (!title) title = story.title;
		if (opts.chapterSeq !== undefined && opts.chapterSeq !== null) {
			selectedChapterSeqs = [opts.chapterSeq];
		}
		if (opts.coverSha256 !== undefined) {
			coverSha256 = opts.coverSha256;
		}
		if (opts.fromBookmark) {
			bookmarkNotice = {
				chapterSeq: opts.chapterSeq ?? "0",
				chapterTitle: opts.fromBookmark.chapterTitle,
				entryCount: opts.fromBookmark.entryCount,
			};
		} else if (opts.chapterSeq !== undefined) {
			bookmarkNotice = null;
		}
		void checkAndroidRecovery();
		void refreshPreview({ keepAcks: true });
	}

	function closeEpub() {
		if (exporting) return;
		dialogOpen = false;
	}

	function toggleChapter(seq: string) {
		const current = new Set(selectedChapterSeqs ?? preview?.chapters.filter(c => c.selected).map(c => c.seq) ?? []);
		if (current.has(seq)) current.delete(seq);
		else current.add(seq);
		selectedChapterSeqs = [...current];
		outcomeNotice = null;
		void refreshPreview({ keepAcks: true });
	}

	function selectAllChapters() {
		if (!preview) return;
		selectedChapterSeqs = preview.chapters.map(c => c.seq);
		outcomeNotice = null;
		void refreshPreview({ keepAcks: true });
	}

	function clearChapters() {
		selectedChapterSeqs = [];
		outcomeNotice = null;
		void refreshPreview({ keepAcks: true });
	}

	function setIncludeIllustrations(on: boolean) {
		includeIllustrations = on;
		outcomeNotice = null;
		void refreshPreview({ keepAcks: true });
	}

	function setCover(sha: string | null) {
		coverSha256 = sha;
		outcomeNotice = null;
		void refreshPreview({ keepAcks: true });
	}

	function setAckBroken(checked: boolean) {
		acknowledgedBroken = checked && preview ? new Set(preview.brokenImages.map(b => b.sha256)) : new Set();
	}

	function setAckConverted(checked: boolean) {
		acknowledgedConverted = checked && preview ? new Set(preview.convertedImages.map(c => c.sha256)) : new Set();
	}

	async function reverifyBroken() {
		outcomeNotice = null;
		await refreshPreview({ keepAcks: false });
	}

	async function exportBook() {
		const sid = epubStoryId;
		if (!sid || exporting || transport.remote) return;
		outcomeNotice = null;

		let active = preview;
		const currentTitle = title.trim() || deps.story(sid)?.title || "";
		const titleChanged = !active || currentTitle !== previewedTitle;
		const authorChanged = !active || author.trim() !== previewedAuthor;
		if (!active || titleChanged || authorChanged) {
			active = await refreshPreview({ keepAcks: true });
			if (!active) return;
		}
		if (!active.canExport || active.coverStatus === "broken") return;
		const brokenOk = active.brokenImages.every(img => acknowledgedBroken.has(img.sha256));
		const convertedOk = active.convertedImages.every(img => acknowledgedConverted.has(img.sha256));
		if (!brokenOk || !convertedOk) return;

		const story = deps.story(sid);
		const activePreviewId = active.previewId;
		exporting = true;
		cancelling = false;
		progress = null;

		let stopProgress: (() => void) | undefined;
		if (transport.events.epubProgressV1) {
			try {
				stopProgress = await transport.events.epubProgressV1.listen(({ payload }) => {
					if (payload.previewId === activePreviewId) progress = payload;
				});
			} catch {
				// Progress updates are optional; export still runs.
			}
		}

		try {
			const fence = deps.fence();
			const { outcome } = await commands.epubExportV1({
				previewId: activePreviewId,
				storyId: sid,
				viewerId: story?.personaId ?? null,
				selectedChapterSeqs: active.chapters.filter(c => c.selected).map(c => c.seq),
				includeIllustrations,
				coverSha256,
				title: active.sanitizedTitle,
				author: active.sanitizedAuthor,
				acknowledgedBrokenSha256s: [...acknowledgedBroken],
				acknowledgedConvertedSha256s: [...acknowledgedConverted],
				expectedVisibilityEpoch: active.visibilityEpoch ?? fence.expectedVisibilityEpoch,
				expectedRestoreGeneration: active.restoreGeneration ?? fence.expectedRestoreGeneration,
			});

			if (outcome.kind === "saved") {
				const text = t("epub.saved", { path: outcome.pathOrUri });
				outcomeNotice = { kind: "info", text };
				showInfo(text);
			} else if (outcome.kind === "savedSyncWarning") {
				outcomeNotice = { kind: "warn", text: t("epub.savedSyncWarning", { path: outcome.pathOrUri }) };
			} else if (outcome.kind === "savedUncertainState") {
				outcomeNotice = { kind: "warn", text: t("epub.savedUncertain") };
				void checkAndroidRecovery();
			} else if (outcome.kind === "cancelled") {
				// Picker cancel preserves ALL UI selections and fetches a fresh previewId.
				if (outcome.partialUri && !outcome.partialDeleted) {
					const extra = outcome.deleteError ? ` (${outcome.deleteError})` : "";
					outcomeNotice = { kind: "warn", text: `${t("epub.partialLeft", { uri: outcome.partialUri })}${extra}` };
				} else {
					outcomeNotice = { kind: "info", text: t("epub.cancelled") };
				}
				if (outcome.recoveryPersisted) void checkAndroidRecovery();
				await refreshPreview({ keepAcks: true });
			} else if (outcome.kind === "failed") {
				let text = t("epub.failed", { code: outcome.code });
				if (outcome.uri && outcome.partial && !outcome.partialDeleted) {
					text = `${text} ${t("epub.partialLeft", { uri: outcome.uri })}`;
				}
				outcomeNotice = { kind: "error", text };
				if (outcome.recoveryPersisted) void checkAndroidRecovery();
				await refreshPreview({ keepAcks: true });
			}
		} catch (error) {
			showError(t("error.export"), error);
			outcomeNotice = { kind: "error", text: explain(error) };
			const code = codeOf(error);
			if (code === "EPUB_STALE_STORY" || code === "EPUB_IMAGES_CHANGED" || code === "EPUB_PREVIEW_MISMATCH") {
				await refreshPreview({ keepAcks: false });
			}
		} finally {
			stopProgress?.();
			exporting = false;
			cancelling = false;
			progress = null;
		}
	}

	async function cancelExport() {
		const active = preview;
		if (!exporting || !active || cancelling) return;
		cancelling = true;
		try {
			const res = await commands.epubCancelV1(active.previewId);
			if (res.alreadyPublishing) {
				outcomeNotice = { kind: "warn", text: t("epub.alreadyPublishing") };
			}
		} catch (error) {
			showError(t("error.export"), error);
		} finally {
			cancelling = false;
		}
	}

	return {
		get activeStoryId() {
			return activeStoryId;
		},
		get chapterFilter() {
			return chapterFilter;
		},
		setChapterFilter(seq: string | null) {
			chapterFilter = seq;
		},
		get chaptersView() {
			return chaptersView;
		},
		setChaptersView(view: ChaptersView) {
			chaptersView = view;
		},
		get picturesScope() {
			return picturesScope;
		},
		setPicturesScope(scope: PicturesScope) {
			picturesScope = scope;
		},
		saveChaptersSnapshot(snap: ChaptersSnapshot) {
			chaptersSnapshot = snap;
		},
		peekChaptersSnapshot(storyId: string): ChaptersSnapshot | null {
			return chaptersSnapshot && chaptersSnapshot.storyId === storyId && chaptersSnapshot.personaEpoch === deps.personaEpoch()
				? chaptersSnapshot
				: null;
		},
		consumeChaptersSnapshot(storyId: string): ChaptersSnapshot | null {
			const found = this.peekChaptersSnapshot(storyId);
			if (found) chaptersSnapshot = null;
			return found;
		},
		savePicturesSnapshot(snap: PicturesSnapshot) {
			picturesSnapshot = snap;
		},
		peekPicturesSnapshot(storyId: string): PicturesSnapshot | null {
			return picturesSnapshot && picturesSnapshot.storyId === storyId && picturesSnapshot.personaEpoch === deps.personaEpoch()
				? picturesSnapshot
				: null;
		},
		consumePicturesSnapshot(storyId: string): PicturesSnapshot | null {
			const found = this.peekPicturesSnapshot(storyId);
			if (found) picturesSnapshot = null;
			return found;
		},
		get bookmarkNotice() {
			return bookmarkNotice;
		},
		setBookmarkNotice(notice: BookmarkChapterNotice | null) {
			bookmarkNotice = notice;
		},
		syncStory,
		turnOver,

		// EPUB export dialog getters & actions
		get dialogOpen() {
			return dialogOpen;
		},
		get epubStoryId() {
			return epubStoryId;
		},
		get remoteBlocked() {
			return Boolean(transport.remote);
		},
		get selectedChapterSeqs() {
			return selectedChapterSeqs;
		},
		get includeIllustrations() {
			return includeIllustrations;
		},
		get coverSha256() {
			return coverSha256;
		},
		get title() {
			return title;
		},
		set title(next: string) {
			title = next;
		},
		get author() {
			return author;
		},
		set author(next: string) {
			author = next;
		},
		get metadataDirty() {
			if (!preview) return false;
			const sid = epubStoryId;
			const currentTitle = title.trim() || (sid ? (deps.story(sid)?.title ?? "") : "");
			return currentTitle !== previewedTitle || author.trim() !== previewedAuthor;
		},
		get preview() {
			return preview;
		},
		get loadingPreview() {
			return loadingPreview;
		},
		get covers() {
			return covers;
		},
		get coversNext() {
			return coversNext;
		},
		get coversTotal() {
			return coversTotal;
		},
		get loadingCovers() {
			return loadingCovers;
		},
		get entries() {
			return entries;
		},
		get entriesNext() {
			return entriesNext;
		},
		get entriesTotal() {
			return entriesTotal;
		},
		get loadingEntries() {
			return loadingEntries;
		},
		get acknowledgedBroken() {
			return acknowledgedBroken;
		},
		get acknowledgedConverted() {
			return acknowledgedConverted;
		},
		get allBrokenAcknowledged() {
			return allBrokenAcknowledged;
		},
		get allConvertedAcknowledged() {
			return allConvertedAcknowledged;
		},
		get canSave() {
			return canSave;
		},
		get exporting() {
			return exporting;
		},
		get cancelling() {
			return cancelling;
		},
		get progress() {
			return progress;
		},
		get outcomeNotice() {
			return outcomeNotice;
		},
		get androidRecovery() {
			return androidRecovery;
		},
		get ackingRecovery() {
			return ackingRecovery;
		},
		openEpub,
		closeEpub,
		refreshPreview,
		reverifyBroken,
		loadCovers,
		loadEntries,
		toggleChapter,
		selectAllChapters,
		clearChapters,
		setIncludeIllustrations,
		setCover,
		setAckBroken,
		setAckConverted,
		checkAndroidRecovery,
		ackAndroidRecovery,
		exportBook,
		cancelExport,
	};
}

export type CollectionState = ReturnType<typeof createCollection>;
