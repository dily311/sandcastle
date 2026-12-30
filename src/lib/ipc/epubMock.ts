import { stripTags } from "$/app/side/moments";
import type {
	commands,
	EpubAndroidRecoveryV1_Serialize as EpubAndroidRecovery,
	EpubCoverCandidateV1_Serialize as EpubCoverCandidate,
	EpubImageRefV1_Serialize as EpubImageRef,
	EpubPreviewChapterV1 as EpubPreviewChapter,
	EpubPreviewEntryV1 as EpubPreviewEntry,
	EpubPreviewV1_Serialize as EpubPreview,
	EpubProgressV1 as EpubProgress,
	IpcErrorV1,
} from "$/lib/bindings";

type EpubCommands = Pick<
	typeof commands,
	| "epubPreviewV1"
	| "epubPreviewCoversV1"
	| "epubPreviewEntriesV1"
	| "epubExportV1"
	| "epubCancelV1"
	| "epubAndroidRecoveryGetV1"
	| "epubAndroidRecoveryAckV1"
>;

interface PreviewState {
	preview: EpubPreview;
	selectedChapterSeqs: string[];
	includeIllustrations: boolean;
	coverSha256: string | null;
	covers: EpubCoverCandidate[];
	entries: EpubPreviewEntry[];
	cancelled: boolean;
	finished: boolean;
}

const PROSE_KINDS = new Set(["user", "assistant"]);

function parseJson(raw: string): Record<string, unknown> {
	try {
		const value: unknown = JSON.parse(raw || "{}");
		return value && typeof value === "object" && !Array.isArray(value) ? (value as Record<string, unknown>) : {};
	} catch {
		return {};
	}
}

function sanitizeText(raw: string): string {
	return stripTags(raw)
		.replace(/<[^>]*>/g, "")
		.replace(/\s+/g, " ")
		.trim();
}

export function createEpubMockHandlers(
	requireStoryReady: () => void,
	engine: () => Omit<typeof commands, keyof EpubCommands>,
	emitProgress: (progress: EpubProgress) => void,
): EpubCommands {
	let serial = 0;
	const sessions = new Map<string, PreviewState>();
	let androidRecovery: EpubAndroidRecovery | null = null;

	return {
		epubPreviewV1: async input => {
			requireStoryReady();
			const stories = await engine().storyListV1(false);
			const story = stories.find(s => s.id === input.storyId);
			if (!story) {
				throw { code: "STORY_NOT_FOUND", message: `Story ${input.storyId} not found`, retryable: false } satisfies IpcErrorV1;
			}
			const marks = await engine().chapterListV1(story.id, []);
			const sortedMarks = marks.toSorted((a, b) => Number(BigInt(a.afterSeq) - BigInt(b.afterSeq)) || Number(BigInt(a.seq) - BigInt(b.seq)));
			const rawChapters = [
				{ seq: "0", title: sortedMarks.length ? "" : story.title, after: 0n, virtualOpening: true },
				...sortedMarks.map(m => ({ seq: m.seq, title: sanitizeText(m.title), after: BigInt(m.afterSeq), virtualOpening: false })),
			];

			const events = [];
			for (let afterSeq: string | null = "0"; afterSeq; ) {
				const page = await engine().storyTimelinePageV1({ storyId: story.id, afterSeq, limit: 500 });
				events.push(...page.events);
				afterSeq = page.hasMore ? page.nextAfterSeq : null;
			}
			const proseEvents = events.filter(
				e => !e.deleted && !e.purged && e.channel === "scene" && PROSE_KINDS.has(e.kind) && sanitizeText(e.body).length > 0,
			);
			const chapterOf = (seq: string) => {
				const target = BigInt(seq);
				let match = rawChapters[0];
				for (const ch of rawChapters) {
					if (target > ch.after) match = ch;
				}
				return match;
			};

			const selectedSet = input.selectedChapterSeqs ? new Set(input.selectedChapterSeqs) : null;
			const counts = new Map<string, { prose: number; images: number }>();
			for (const ch of rawChapters) counts.set(ch.seq, { prose: 0, images: 0 });
			const imageTable: EpubImageRef[] = [];
			const imageIndex = new Map<string, number>();
			const covers: EpubCoverCandidate[] = [];
			const storyMeta = parseJson(story.metaJson);
			const storyAssets = storyMeta.assets && typeof storyMeta.assets === "object" ? (storyMeta.assets as Record<string, unknown>) : {};
			const storyCoverSha = typeof storyAssets.backgroundBlobSha256 === "string" ? storyAssets.backgroundBlobSha256 : null;

			const entries: EpubPreviewEntry[] = [];
			for (const ev of proseEvents) {
				const ch = chapterOf(ev.seq);
				const c = counts.get(ch.seq)!;
				c.prose++;
				const meta = parseJson(ev.metaJson);
				const attachments = Array.isArray(meta.attachments) ? meta.attachments.filter((x): x is string => typeof x === "string") : [];
				const refs: number[] = [];
				for (const sha of attachments) {
					c.images++;
					let idx = imageIndex.get(sha);
					if (idx === undefined) {
						idx = imageTable.length;
						imageIndex.set(sha, idx);
						const status = input.includeIllustrations || input.coverSha256 === sha ? "valid" : "unchecked";
						imageTable.push({ index: idx, sha256: sha, mimeType: "image/png", status, width: 512, height: 512 });
						covers.push({
							sha256: sha,
							sourceSeq: ev.seq,
							chapterSeq: ch.seq,
							mimeType: "image/png",
							width: 512,
							height: 512,
							isStoryCover: sha === storyCoverSha,
							status,
						});
					}
					if (input.includeIllustrations && refs.length < 32) refs.push(idx);
				}
				if (!selectedSet || selectedSet.has(ch.seq)) {
					const clean = sanitizeText(ev.body);
					entries.push({
						seq: ev.seq,
						chapterSeq: ch.seq,
						kind: ev.kind === "user" ? "user" : "assistant",
						blocks: ev.actorName
							? [{ kind: "dialogue", speaker: sanitizeText(ev.actorName), paragraphs: [clean] }]
							: [{ kind: "narration", paragraphs: [clean] }],
						imageRefs: refs,
						omittedPlacementCount: 0,
						omittedBlockCount: 0,
						truncated: false,
					});
				}
			}

			const chapters: EpubPreviewChapter[] = rawChapters
				.filter((ch, i) => i > 0 || (counts.get(ch.seq)?.prose ?? 0) > 0 || sortedMarks.length === 0)
				.map(ch => {
					const c = counts.get(ch.seq) ?? { prose: 0, images: 0 };
					return {
						seq: ch.seq,
						title: ch.title,
						proseCount: c.prose,
						imageCount: c.images,
						empty: c.prose === 0,
						selected: !selectedSet || selectedSet.has(ch.seq),
						virtualOpening: ch.virtualOpening,
					};
				});

			const selectedChapters = chapters.filter(c => c.selected);
			const nonEmptySelected = selectedChapters.filter(c => !c.empty);
			const sanitizedTitle = sanitizeText(input.titleOverride ?? story.title) || sanitizeText(story.title) || "Untitled";
			const sanitizedAuthor = sanitizeText(input.authorOverride ?? "");
			const previewId = `mock-epub-${++serial}`;
			const coverSha256 = input.coverSha256 ?? null;
			const coverCandidate = coverSha256 ? covers.find(c => c.sha256 === coverSha256) : undefined;
			const coverStatus = coverSha256 ? (coverCandidate ? "valid" : "broken") : "unchecked";
			const totalEntries = entries.length;
			const canExport = totalEntries > 0 && coverStatus !== "broken";
			const estimatedBytes = String(4096 + totalEntries * 256 + (input.includeIllustrations ? imageTable.length * 4096 : 0));

			const preview: EpubPreview = {
				previewId,
				storyId: story.id,
				viewerId: input.viewerId ?? story.personaId ?? null,
				sanitizedTitle,
				sanitizedAuthor,
				chapters,
				selectedChapterCount: selectedChapters.length,
				outputChapterCount: nonEmptySelected.length,
				totalEntries,
				sanitizeBudgetDroppedCount: 0,
				estimatedBytes,
				canExport,
				blockReason: totalEntries === 0 ? "EMPTY_BOOK" : coverStatus === "broken" ? "EPUB_BROKEN_COVER" : null,
				imageTable,
				warnings: selectedChapters
					.filter(c => c.empty)
					.map(c => ({ code: "emptyChapterOmitted" as const, chapterSeq: c.seq, title: c.title })),
				brokenImages: [],
				convertedImages: [],
				coverSha256,
				coverStatus,
				visibilityEpoch: story.visibilityEpoch ?? "1",
				restoreGeneration: story.restoreGeneration ?? "1",
			};

			sessions.set(previewId, {
				preview,
				selectedChapterSeqs: selectedChapters.map(c => c.seq),
				includeIllustrations: input.includeIllustrations,
				coverSha256,
				covers,
				entries,
				cancelled: false,
				finished: false,
			});

			return structuredClone(preview);
		},

		epubPreviewCoversV1: async (previewId, cursor, limit) => {
			requireStoryReady();
			const session = sessions.get(previewId);
			if (!session) {
				throw { code: "EPUB_STALE_STORY", message: "Preview session expired", retryable: false } satisfies IpcErrorV1;
			}
			const start = cursor ?? 0;
			const safeLimit = Math.max(1, Math.min(limit, 50));
			const items = session.covers.slice(start, start + safeLimit);
			const nextCursor = start + items.length < session.covers.length ? start + items.length : null;
			return { previewId, items: structuredClone(items), nextCursor, total: session.covers.length };
		},

		epubPreviewEntriesV1: async (previewId, cursor, limit) => {
			requireStoryReady();
			const session = sessions.get(previewId);
			if (!session) {
				throw { code: "EPUB_STALE_STORY", message: "Preview session expired", retryable: false } satisfies IpcErrorV1;
			}
			const after = cursor ? BigInt(cursor) : 0n;
			const safeLimit = Math.max(1, Math.min(limit, 50));
			const matching = session.entries.filter(e => BigInt(e.seq) > after);
			const items = matching.slice(0, safeLimit);
			const nextCursor = matching.length > items.length ? (items.at(-1)?.seq ?? null) : null;
			return { previewId, items: structuredClone(items), nextCursor, total: session.entries.length };
		},

		epubExportV1: async input => {
			requireStoryReady();
			const session = sessions.get(input.previewId);
			if (!session) {
				throw { code: "EPUB_STALE_STORY", message: "Preview session expired", retryable: false } satisfies IpcErrorV1;
			}
			if (!session.preview.canExport || session.preview.totalEntries === 0) {
				throw { code: "EPUB_EMPTY_BOOK", message: "No exportable content", retryable: false } satisfies IpcErrorV1;
			}
			if (
				sanitizeText(input.title) !== session.preview.sanitizedTitle ||
				sanitizeText(input.author) !== session.preview.sanitizedAuthor
			) {
				throw { code: "EPUB_PREVIEW_MISMATCH", message: "Title or author changed since preview", retryable: false } satisfies IpcErrorV1;
			}
			emitProgress({ previewId: input.previewId, phase: "writing", done: 1, total: Math.max(1, session.preview.outputChapterCount) });
			session.finished = true;
			emitProgress({ previewId: input.previewId, phase: "saved", done: Math.max(1, session.preview.outputChapterCount), total: Math.max(1, session.preview.outputChapterCount) });
			return {
				outcome: {
					kind: "saved",
					pathOrUri: `mock://${input.storyId}/${session.preview.sanitizedTitle}.epub`,
				},
			};
		},

		epubCancelV1: async previewId => {
			requireStoryReady();
			const session = sessions.get(previewId);
			if (!session) {
				return { cancelled: false, alreadyPublishing: false, alreadyFinished: false, alreadyCancelled: false };
			}
			if (session.finished) {
				return { cancelled: false, alreadyPublishing: false, alreadyFinished: true, alreadyCancelled: false };
			}
			if (session.cancelled) {
				return { cancelled: false, alreadyPublishing: false, alreadyFinished: false, alreadyCancelled: true };
			}
			session.cancelled = true;
			return { cancelled: true, alreadyPublishing: false, alreadyFinished: false, alreadyCancelled: false };
		},

		epubAndroidRecoveryGetV1: async () => {
			requireStoryReady();
			return structuredClone(androidRecovery);
		},

		epubAndroidRecoveryAckV1: async reportId => {
			requireStoryReady();
			if (!reportId.trim()) {
				throw { code: "VALIDATION_ERROR", message: "reportId is required", retryable: false } satisfies IpcErrorV1;
			}
			if (androidRecovery && androidRecovery.reportId === reportId) {
				androidRecovery = null;
			}
			return { ok: true, code: null };
		},
	};
}
