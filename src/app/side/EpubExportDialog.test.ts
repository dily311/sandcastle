import { cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/svelte";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type { EpubPreviewV1_Serialize as EpubPreview } from "$/lib/bindings";
import App from "$/app/App.svelte";
import { createMockTransport } from "$/lib/ipc/mockTransport";
import { toasts } from "$/ui/notices.svelte";
import { setNarrow } from "../../../vitest.setup";
import { t } from "$/i18n/index.svelte";

async function openFromExportSplit(scope: ReturnType<typeof within>) {
	expect(scope.queryByRole("button", { name: t("epub.open") })).toBeNull();
	await fireEvent.click(await scope.findByRole("button", { name: t("export.format") }));
	await fireEvent.click(await screen.findByRole("menuitemradio", { name: t("export.epub") }));
	expect(localStorage.getItem("sandcastle.export")).toBe("epub");
	await fireEvent.click(scope.getByRole("button", { name: t("export.run") }));
}

function basePreview(overrides: Partial<EpubPreview> = {}): EpubPreview {
	return {
		previewId: "preview-1",
		storyId: "story-root",
		viewerId: "person-me",
		sanitizedTitle: "Bookstore Reunion",
		sanitizedAuthor: "",
		chapters: [
			{ seq: "0", title: "", proseCount: 2, imageCount: 0, empty: false, selected: true, virtualOpening: true },
			{ seq: "5", title: "2장 재회", proseCount: 3, imageCount: 1, empty: false, selected: true, virtualOpening: false },
		],
		selectedChapterCount: 2,
		outputChapterCount: 2,
		totalEntries: 5,
		sanitizeBudgetDroppedCount: 0,
		estimatedBytes: "8192",
		canExport: true,
		blockReason: null,
		imageTable: [],
		warnings: [],
		brokenImages: [],
		convertedImages: [],
		coverSha256: null,
		coverStatus: "unchecked",
		visibilityEpoch: "1",
		restoreGeneration: "1",
		...overrides,
	};
}

beforeEach(() => {
	history.replaceState(null, "", "#/story/story-root");
	localStorage.clear();
	setNarrow(false);
	let made = 0;
	vi.stubGlobal("URL", class extends URL {
		static createObjectURL = () => `blob:${made++}`;
		static revokeObjectURL = () => {};
	});
});

afterEach(() => {
	cleanup();
	toasts.length = 0;
	vi.unstubAllGlobals();
	vi.restoreAllMocks();
});

describe("수집 흐름과 전역 EPUB 내보내기 대화상자 (7개 UX 인수 검증)", () => {
	it("UX1+UX2+UX3: 북마크 <-> 이미지 탭 전환 시 챕터 필터 유지, 북마크 선택 시 챕터 전체 수록 안내, 원문 이동 후 복귀 시 스크롤·페이지 복원", async () => {
		const transport = createMockTransport();
		await transport.commands.chapterSplitV1({
			storyId: "story-root",
			afterSeq: "1",
			title: "2장 재회",
			audienceIds: ["person-me"],
		});
		const chapters = await transport.commands.chapterListV1("story-root", []);
		const ch2 = chapters[0];
		await transport.commands.storyAppendEventV1({
			storyId: "story-root",
			channel: "scene",
			kind: "assistant",
			actorId: "person-yuna",
			audienceIds: ["person-me", "person-yuna"],
			body: "서점 창가에서 다시 만났다.",
		});
		const tl = await transport.commands.storyTimelinePageV1({ storyId: "story-root", limit: 50 });
		const latestEvent = tl.events.at(-1)!;
		await transport.commands.readAnnotationUpsertV1({
			storyId: "story-root",
			viewerId: "person-me",
			eventSeq: latestEvent.seq,
			kind: "bookmark",
			note: "재회의 순간",
		});

		const picsSpy = vi.spyOn(transport.commands, "storyPicturesV1").mockResolvedValue({ items: [], next: null, total: 0 });

		render(App, { transport });
		const aside = within(await screen.findByRole("complementary", { name: "이야기 정보" }, { timeout: 10000 }));

		// Open Chapters tab and switch to Bookmarks view
		await fireEvent.click(aside.getByRole("tab", { name: "목차" }));
		await fireEvent.click(aside.getByRole("button", { name: "모아 보기" }));
		await fireEvent.click(await screen.findByRole("menuitemradio", { name: "북마크만" }));

		// UX1: Select chapter filter in Bookmarks view and switch to Pictures tab
		const chapterFilterBtn = await aside.findByRole("button", { name: /챕터 필터/ });
		await fireEvent.click(chapterFilterBtn);
		await fireEvent.click(await screen.findByRole("option", { name: /2장 재회/ }));

		// UX2+UX3: Scroll down in the right sidebar tabpanel, click bookmark card ->
		// shows explicit chapter-whole notice AND jumps to original (saving scroll snapshot)
		const tabpanel = document.querySelector<HTMLElement>("[role=tabpanel]")!;
		tabpanel.scrollTop = 180;
		const bookmarkBtn = await aside.findByRole("button", { name: '"재회의 순간"' });
		await fireEvent.click(bookmarkBtn);
		const inlineNotice = await aside.findByRole("status");
		expect(inlineNotice).toHaveTextContent(/2장 재회/);
		expect(inlineNotice).toHaveTextContent(/챕터 전체/);

		// Switch to Pictures tab -> chapter filter preserved and passed as 4th arg to storyPicturesV1
		await fireEvent.click(aside.getByRole("tab", { name: "이미지" }));
		await waitFor(() => expect(picsSpy).toHaveBeenCalledWith("story-root", null, expect.any(Number), ch2.seq));

		// Return to Chapters tab -> scrollTop restored to 180 and chapter filter still preserved
		tabpanel.scrollTop = 0;
		await fireEvent.click(aside.getByRole("tab", { name: "목차" }));
		await waitFor(() => expect(document.querySelector<HTMLElement>("[role=tabpanel]")?.scrollTop).toBe(180));

		// Clicking "이 챕터 담기" on bookmark opens global EPUB dialog with bookmark chapter notice
		await fireEvent.click(await aside.findByRole("button", { name: "이 챕터 담기" }));
		const dialog = within(await screen.findByRole("dialog", { name: "EPUB 전자책 내보내기" }));
		const bookmarkNotice = dialog.getByRole("status");
		expect(bookmarkNotice).toHaveTextContent(/2장 재회/);
		expect(bookmarkNotice).toHaveTextContent(/챕터 전체/);
	}, 15000);

	it("UX4: 분기 또는 다른 이야기로 전환하면 EPUB 선택 상태를 초기화하고 이전 미리 보기를 폐기한다", async () => {
		const transport = createMockTransport();
		const branch = await transport.commands.storyForkV1({
			parentStoryId: "story-root",
			forkSeq: null,
			title: "다른 분기",
		});
		const previewSpy = vi.spyOn(transport.commands, "epubPreviewV1").mockImplementation(async input =>
			basePreview({
				previewId: `p-${input.storyId}`,
				storyId: input.storyId,
				sanitizedTitle: input.titleOverride ?? (input.storyId === branch.id ? "다른 분기" : "Bookstore Reunion"),
				sanitizedAuthor: input.authorOverride ?? "",
			}),
		);

		render(App, { transport });
		const aside = within(await screen.findByRole("complementary", { name: "이야기 정보" }, { timeout: 10000 }));
		await openFromExportSplit(aside);

		const dialog = within(await screen.findByRole("dialog", { name: "EPUB 전자책 내보내기" }));
		const authorInput = await dialog.findByLabelText("저자 표시명");
		await fireEvent.input(authorInput, { target: { value: "홍길동" } });
		expect(authorInput).toHaveValue("홍길동");

		// Close dialog and navigate to branch story
		await fireEvent.click(dialog.getAllByRole("button", { name: "닫기" })[0]);
		await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
		history.pushState({ depth: 1 }, "", `#/story/${branch.id}`);
		await fireEvent(window, new PopStateEvent("popstate"));

		// Re-open EPUB dialog on the branch -> author and title were reset to branch defaults
		await openFromExportSplit(aside);
		const branchDialog = within(await screen.findByRole("dialog", { name: "EPUB 전자책 내보내기" }));
		await waitFor(() => expect(previewSpy).toHaveBeenCalledWith(expect.objectContaining({ storyId: branch.id, selectedChapterSeqs: null, coverSha256: null })));
		expect(branchDialog.getByLabelText("저자 표시명")).toHaveValue("");
	}, 15000);

	it("UX5+UX6: 파일 선택 취소 시 선택 유지 + 새 previewId 발급 + 부분 파일 경고, 외부 공유 주의 문구 상시 표시, 진행/취소 및 Android 복구 배너", async () => {
		const transport = createMockTransport();
		let previewSeq = 0;
		const previewSpy = vi.spyOn(transport.commands, "epubPreviewV1").mockImplementation(async input =>
			basePreview({
				previewId: `preview-${++previewSeq}`,
				sanitizedTitle: input.titleOverride ?? "Bookstore Reunion",
				sanitizedAuthor: input.authorOverride ?? "",
				chapters: [
					{ seq: "0", title: "", proseCount: 2, imageCount: 0, empty: false, selected: !input.selectedChapterSeqs || input.selectedChapterSeqs.includes("0"), virtualOpening: true },
					{ seq: "5", title: "2장 재회", proseCount: 3, imageCount: 1, empty: false, selected: !input.selectedChapterSeqs || input.selectedChapterSeqs.includes("5"), virtualOpening: false },
				],
			}),
		);
		vi.spyOn(transport.commands, "epubPreviewCoversV1").mockResolvedValue({
			previewId: "preview-1",
			items: [
				{ sha256: "c".repeat(64), sourceSeq: "3", chapterSeq: "5", mimeType: "image/png", width: 400, height: 600, isStoryCover: true, status: "unchecked" },
			],
			nextCursor: null,
			total: 1,
		});
		vi.spyOn(transport.commands, "epubPreviewEntriesV1").mockResolvedValue({
			previewId: "preview-1",
			items: [
				{ seq: "1", chapterSeq: "0", kind: "assistant", blocks: [{ kind: "dialogue", speaker: "Yuna", paragraphs: ["서점에서 만나요."] }], imageRefs: [], omittedPlacementCount: 0, omittedBlockCount: 0, truncated: false },
			],
			nextCursor: null,
			total: 1,
		});
		vi.spyOn(transport.commands, "epubAndroidRecoveryGetV1").mockResolvedValue({
			reportId: "rep-42",
			state: "Finalizing",
			displayName: "reunion.epub",
			uri: "content://docs/reunion.epub",
			outcomeCode: "UNCERTAIN_FINALIZING",
			partialDeleted: false,
			autoDeleteBlocked: true,
			createdAtMs: "1700000000000",
		});
		const ackSpy = vi.spyOn(transport.commands, "epubAndroidRecoveryAckV1").mockResolvedValue({ ok: true, code: null });

		let resolveSecondExport!: (v: { outcome: { kind: "saved"; pathOrUri: string } }) => void;
		const exportSpy = vi
			.spyOn(transport.commands, "epubExportV1")
			.mockResolvedValueOnce({
				outcome: {
					kind: "cancelled",
					partialUri: "content://docs/partial.epub",
					partialDeleted: false,
					deleteError: "EACCES",
					recoveryPersisted: false,
				},
			})
			.mockImplementationOnce(
				() =>
					new Promise(resolve => {
						resolveSecondExport = resolve;
					}),
			);
		const cancelSpy = vi.spyOn(transport.commands, "epubCancelV1").mockResolvedValue({
			cancelled: true,
			alreadyPublishing: false,
			alreadyFinished: false,
			alreadyCancelled: false,
		});

		render(App, { transport });
		const aside = within(await screen.findByRole("complementary", { name: "이야기 정보" }, { timeout: 10000 }));
		await openFromExportSplit(aside);

		const dialog = within(await screen.findByRole("dialog", { name: "EPUB 전자책 내보내기" }));

		// UX6: External sharing privacy notice is ALWAYS visible before saving
		expect(dialog.getByRole("note")).toHaveTextContent(/외부로 공유하기 전에 저작권과 개인정보를 확인해 주세요/);

		// Android recovery banner is visible and acknowledgeable
		expect(await dialog.findByText(/이전 EPUB 저장 복구 안내/)).toBeInTheDocument();
		expect(dialog.getByText(/content:\/\/docs\/reunion\.epub/)).toBeInTheDocument();
		await fireEvent.click(dialog.getByRole("button", { name: "확인함" }));
		await waitFor(() => expect(ackSpy).toHaveBeenCalledWith("rep-42"));

		// Edit author & verify cover candidate status rendered
		const authorInput = dialog.getByLabelText("저자 표시명");
		await fireEvent.input(authorInput, { target: { value: "작가 A" } });
		expect(await dialog.findByText("미확인")).toBeInTheDocument();
		expect(await dialog.findByText("서점에서 만나요.")).toBeInTheDocument();

		// UX6: Dialog survives sidebar tab switch because it is mounted globally in AppShell
		await fireEvent.click(aside.getByRole("tab", { name: "목차" }));
		expect(screen.getByRole("dialog", { name: "EPUB 전자책 내보내기" })).toBeInTheDocument();

		// UX5: Save -> OS picker cancelled with partial-delete failure -> preserves author + refreshes fresh previewId
		await fireEvent.click(dialog.getByRole("button", { name: "EPUB 저장…" }));
		await waitFor(() => expect(exportSpy).toHaveBeenCalledTimes(1));
		const firstExportPreviewId = exportSpy.mock.calls[0][0].previewId;
		expect(dialog.getByLabelText("저자 표시명")).toHaveValue("작가 A");
		expect(await dialog.findByText(/content:\/\/docs\/partial\.epub/)).toBeInTheDocument();
		await waitFor(() => expect(previewSpy.mock.calls.length).toBeGreaterThanOrEqual(3));

		// Second export uses the FRESH previewId, renders progress updates, and supports cancel button
		await fireEvent.click(dialog.getByRole("button", { name: "EPUB 저장…" }));
		await waitFor(() => expect(exportSpy).toHaveBeenCalledTimes(2));
		const secondExportPreviewId = exportSpy.mock.calls[1][0].previewId;
		expect(secondExportPreviewId).not.toBe(firstExportPreviewId);

		transport.emitEpubProgress({ previewId: secondExportPreviewId, phase: "writing", done: 1, total: 2 });
		expect(await dialog.findByText(/writing \(1 \/ 2\)/)).toBeInTheDocument();

		await fireEvent.click(dialog.getByRole("button", { name: "내보내기 취소" }));
		await waitFor(() => expect(cancelSpy).toHaveBeenCalledWith(secondExportPreviewId));

		resolveSecondExport({ outcome: { kind: "saved", pathOrUri: "C:\\books\\reunion.epub" } });
		expect(await dialog.findByText(/C:\\books\\reunion\.epub/)).toBeInTheDocument();
	});

	it("UX7: 손상·변환 이미지는 명시적 동의 전까지 저장을 막고, 다시 확인 버튼으로 epubPreviewV1을 재검증한다", async () => {
		const transport = createMockTransport();
		const brokenSha = "d".repeat(64);
		const convertedSha = "e".repeat(64);
		const previewSpy = vi
			.spyOn(transport.commands, "epubPreviewV1")
			.mockResolvedValueOnce(
				basePreview({
					previewId: "preview-broken-1",
					brokenImages: [{ sha256: brokenSha, reason: "missing", sourceSeq: "4", chapterSeq: "5" }],
					convertedImages: [{ sha256: convertedSha, fromMime: "image/webp", toMime: "image/png", width: 800, height: 600 }],
				}),
			)
			.mockResolvedValueOnce(
				basePreview({
					previewId: "preview-broken-2",
					brokenImages: [{ sha256: brokenSha, reason: "missing", sourceSeq: "4", chapterSeq: "5" }],
					convertedImages: [{ sha256: convertedSha, fromMime: "image/webp", toMime: "image/png", width: 800, height: 600 }],
				}),
			);
		const exportSpy = vi.spyOn(transport.commands, "epubExportV1").mockResolvedValue({
			outcome: { kind: "saved", pathOrUri: "C:\\books\\ok.epub" },
		});

		render(App, { transport });
		const aside = within(await screen.findByRole("complementary", { name: "이야기 정보" }, { timeout: 10000 }));
		await openFromExportSplit(aside);

		const dialog = within(await screen.findByRole("dialog", { name: "EPUB 전자책 내보내기" }));
		expect(await dialog.findByText(/누락·손상된 이미지 \(1개\)/)).toBeInTheDocument();
		expect(dialog.getByText(/형식이 변환되는 이미지 \(1개\)/)).toBeInTheDocument();

		// Save is disabled until both acknowledgments are checked
		const saveBtn = dialog.getByRole("button", { name: "EPUB 저장…" });
		expect(saveBtn).toBeDisabled();

		// Click "다시 확인" -> refreshes epubPreviewV1
		await fireEvent.click(dialog.getByRole("button", { name: "다시 확인" }));
		await waitFor(() => expect(previewSpy).toHaveBeenCalledTimes(2));
		expect(saveBtn).toBeDisabled();

		// Check broken ack only -> still disabled (converted not yet acked)
		await fireEvent.click(dialog.getByLabelText(/누락·손상된 이미지를 제외/));
		expect(saveBtn).toBeDisabled();

		// Check converted ack -> now enabled and passes both acknowledged SHA lists to epubExportV1
		await fireEvent.click(dialog.getByLabelText(/PNG\/JPEG 변환에 동의/));
		expect(saveBtn).toBeEnabled();

		await fireEvent.click(saveBtn);
		await waitFor(() => expect(exportSpy).toHaveBeenCalledTimes(1));
		expect(exportSpy.mock.calls[0][0]).toMatchObject({
			previewId: "preview-broken-2",
			acknowledgedBrokenSha256s: [brokenSha],
			acknowledgedConvertedSha256s: [convertedSha],
		});
	});
});
