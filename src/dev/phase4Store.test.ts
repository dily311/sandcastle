import { describe, expect, it } from "vitest";
import { createMockTransport, fixtures, phase1Fixtures, phase4Fixtures } from "$/lib/ipc/mockTransport";
import {
	createPhase4Store,
	parseMemoryCompressOutcome,
	parseMemoryExtractOutcome,
} from "./phase4Store.svelte";

describe("Phase 4 store & fixture-backed mock", () => {
	it("upserts & lists character memories with empty-viewer rejection and S1 group privacy filter", async () => {
		const transport = createMockTransport();
		const phase4 = createPhase4Store(transport);

		// Empty viewerIds rejected
		const emptyList = await phase4.listCharacterMemories("story-root", [], false, false);
		expect(emptyList).toHaveLength(0);
		expect(phase4.charMemError).toContain("VALIDATION_ERROR");

		// Single viewer sees their seeded private memory cm-001
		const single = await phase4.listCharacterMemories("story-root", ["person-yuna"], false, false);
		expect(single.some(m => m.id === "cm-001" && m.isPrivate && m.status === "active")).toBe(true);

		// Upsert a public character memory tied to event seq 1 (witnessed by me, yuna, minji)
		const publicMem = await phase4.upsertCharacterMemory({
			storyId: "story-root",
			ownerId: "person-yuna",
			topicKey: "shared_coffee_spot",
			summary: "Everyone likes the corner cafe by the bookstore.",
			emotion: "content",
			tension: "calm",
			storyDate: "2026-12-20",
			originSeq: "1",
			isPrivate: false,
		});
		expect(publicMem).not.toBeNull();
		expect(publicMem?.status).toBe("active");
		expect(publicMem?.isPrivate).toBe(false);
		expect(publicMem?.userOverride).toBe(true);

		// Group secret filter explicitly true hides private cm-001 while keeping shared public memory
		const filteredExplicit = await phase4.listCharacterMemories("story-root", ["person-yuna"], true, false);
		expect(filteredExplicit.some(m => m.isPrivate)).toBe(false);
		expect(filteredExplicit.some(m => m.topicKey === "shared_coffee_spot")).toBe(true);

		// Multi-viewer (>= 2) automatically enforces group filter and hides private cm-001
		const filteredMulti = await phase4.listCharacterMemories(
			"story-root",
			["person-yuna", "person-minji"],
			false,
			false,
		);
		expect(filteredMulti.some(m => m.id === "cm-001")).toBe(false);
		expect(filteredMulti.some(m => m.topicKey === "shared_coffee_spot")).toBe(true);
	});

	it("lists witness-scoped summaries, rejects empty viewers, and omits arcs with no visible blocks", async () => {
		const transport = createMockTransport();
		const phase4 = createPhase4Store(transport);

		const empty = await phase4.listSummaries("story-root", [], false);
		expect(empty).toBeNull();
		expect(phase4.summariesError).toContain("VALIDATION_ERROR");

		// Authorized viewers see episode, neutral arc title, and arcBlock
		const visible = await phase4.listSummaries("story-root", ["person-yuna", "person-minji"], false);
		expect(visible).not.toBeNull();
		expect(visible?.episodes.some(e => e.id === "ep-001")).toBe(true);
		expect(visible?.arcs.some(a => a.title === "Arc T2 #1-20")).toBe(true);
		expect(visible?.arcBlocks.some(b => b.id === "blk-001")).toBe(true);

		// Outsider viewer sees zero episodes, zero blocks, and zero arcs
		const outsider = await phase4.listSummaries("story-root", ["person-stranger"], false);
		expect(outsider?.episodes).toHaveLength(0);
		expect(outsider?.arcBlocks).toHaveLength(0);
		expect(outsider?.arcs).toHaveLength(0);
	});

	it("looks up used memories audit trail and watermark/stale counter", async () => {
		const transport = createMockTransport();
		const phase4 = createPhase4Store(transport);

		const used = await phase4.getUsedForEvent("story-root", "2");
		expect(used).toHaveLength(phase4Fixtures.usedMemories.length);
		expect(used[0].memoryKind).toBe("world_fact");
		expect(used[1].memoryKind).toBe("character_memory");

		const missing = await phase4.getUsedForEvent("story-root", "999");
		expect(missing).toHaveLength(0);

		const wm = await phase4.getWatermark("story-root", "scene");
		expect(wm).toEqual(phase4Fixtures.watermark);

		const emptyWm = await phase4.getWatermark("story-root", "dm:new");
		expect(emptyWm).toEqual({
			storyId: "story-root",
			channel: "dm:new",
			lastExtractedSeq: "0",
			lastCompressedSeq: "0",
			staleCount: 0,
		});
	});

	it("runs recall preview with empty-speaker rejection, open-promise priority, group filter, and explicit budgets", async () => {
		const transport = createMockTransport();
		const phase4 = createPhase4Store(transport);

		// Empty speakerIds rejected
		const bad = await phase4.previewRecall({
			...phase4Fixtures.recallPreviewInput,
			speakerIds: [],
		});
		expect(bad).toBeNull();
		expect(phase4.recallPreviewError).toContain("VALIDATION_ERROR");

		// Single speaker sees open promise ranked FIRST + private character memory
		const singlePreview = await phase4.previewRecall(phase4Fixtures.recallPreviewInput);
		expect(singlePreview).not.toBeNull();
		expect(singlePreview?.shortTermBudgetTokens).toBe(1000);
		expect(singlePreview?.recalledBudgetTokens).toBe(2000);
		expect(singlePreview?.usedMemories.length).toBeGreaterThanOrEqual(2);
		expect(singlePreview?.usedMemories[0].memoryKind).toBe("world_fact");
		expect(singlePreview?.usedMemories[0].label).toContain("promise:");
		expect(singlePreview?.usedMemories.some(u => u.memoryId === "cm-001")).toBe(true);
		expect(singlePreview?.formattedBlock).toContain("promise:");

		// groupSecretFilter=true hides private cm-001
		const groupPreview = await phase4.previewRecall({
			...phase4Fixtures.recallPreviewInput,
			groupSecretFilter: true,
		});
		expect(groupPreview?.usedMemories.some(u => u.memoryId === "cm-001")).toBe(false);

		// channel starting with "group:" forces group privacy filter even when flag is false
		const groupChanPreview = await phase4.previewRecall({
			...phase4Fixtures.recallPreviewInput,
			channel: "group:cafe",
			groupSecretFilter: false,
		});
		expect(groupChanPreview?.usedMemories.some(u => u.memoryId === "cm-001")).toBe(false);

		// Multi-character speaker/audience triggers group privacy filter
		const multiCharPreview = await phase4.previewRecall({
			...phase4Fixtures.recallPreviewInput,
			speakerIds: ["person-yuna"],
			audienceIds: ["person-me", "person-yuna", "person-minji"],
			groupSecretFilter: false,
		});
		expect(multiCharPreview?.usedMemories.some(u => u.memoryId === "cm-001")).toBe(false);

		// Tight recalled budget excludes recalled items cleanly
		const tightPreview = await phase4.previewRecall({
			...phase4Fixtures.recallPreviewInput,
			shortTermBudgetTokens: 5,
			recalledBudgetTokens: 5,
		});
		expect(tightPreview?.shortTermBudgetTokens).toBe(5);
		expect(tightPreview?.recalledBudgetTokens).toBe(5);
		expect(tightPreview?.usedMemories).toHaveLength(0);
	});

	it("submits background extract and compress tasks, parses outcome payloads, and reuses identical compressed blocks at 0 cost", async () => {
		const transport = createMockTransport();
		const phase4 = createPhase4Store(transport);
		await phase4.start();

		try {
			// Extract job
			const extTask = await phase4.startExtract({
				...phase4Fixtures.extractInput,
				requestId: "ext-test-001",
				startSeq: "6",
				endSeq: "10",
			});
			expect(extTask).not.toBeNull();
			expect(extTask?.taskType).toBe("memory_extract_v1");

			const extDone = await phase4.waitForTaskCompletion(extTask!.id);
			expect(extDone?.status).toBe("completed");
			const extOutcome = parseMemoryExtractOutcome(extDone?.resultText);
			expect(extOutcome).not.toBeNull();
			expect(extOutcome?.writtenEpisode).toBe(true);
			expect(extOutcome?.endSeq).toBe("10");

			const wmAfterExt = await phase4.getWatermark("story-root", "scene");
			expect(wmAfterExt?.lastExtractedSeq).toBe("10");

			// Compress job — first run creates a neutral Arc + witness-scoped arc_block
			const cmpTask1 = await phase4.startCompress({
				...phase4Fixtures.compressInput,
				requestId: "cmp-test-001",
				startSeq: "6",
				endSeq: "10",
				tier: 2,
			});
			expect(cmpTask1).not.toBeNull();
			expect(cmpTask1?.taskType).toBe("memory_compress_v1");

			const cmpDone1 = await phase4.waitForTaskCompletion(cmpTask1!.id);
			expect(cmpDone1?.status).toBe("completed");
			const cmpOutcome1 = parseMemoryCompressOutcome(cmpDone1?.resultText);
			expect(cmpOutcome1?.createdBlocks).toBe(1);
			expect(cmpOutcome1?.reusedBlocks).toBe(0);
			expect(cmpOutcome1?.settledMicrousd).toBe("85");

			const sums = await phase4.listSummaries("story-root", ["person-me", "person-yuna"], false);
			expect(sums?.arcs.some(a => a.title === "Arc T2 #6-10")).toBe(true);

			// Compress job — re-run on identical sources reuses block at 0 microusd
			const cmpTask2 = await phase4.startCompress({
				...phase4Fixtures.compressInput,
				requestId: "cmp-test-002",
				startSeq: "6",
				endSeq: "10",
				tier: 2,
			});
			const cmpDone2 = await phase4.waitForTaskCompletion(cmpTask2!.id);
			expect(cmpDone2?.status).toBe("completed");
			const cmpOutcome2 = parseMemoryCompressOutcome(cmpDone2?.resultText);
			expect(cmpOutcome2?.createdBlocks).toBe(0);
			expect(cmpOutcome2?.reusedBlocks).toBe(1);
			expect(cmpOutcome2?.settledMicrousd).toBe("0");
		} finally {
			phase4.destroy();
		}
	});

	it.each(["degraded", "initializationFailed"] as const)(
		"surfaces STORY_STORE_UNAVAILABLE in %s mode across Phase 4 commands",
		async phase => {
			const transport = createMockTransport({ health: fixtures.healthStates[phase] });
			const phase4 = createPhase4Store(transport);

			await phase4.getWatermark("story-root", "scene");
			expect(phase4.storyUnavailable).toBe(true);
			expect(phase4.watermarkError).toContain(phase1Fixtures.errors.storyStoreUnavailable.code);

			await phase4.listCharacterMemories("story-root", ["person-yuna"], false, false);
			expect(phase4.charMemError).toContain(phase1Fixtures.errors.storyStoreUnavailable.code);

			await phase4.listSummaries("story-root", ["person-yuna"], false);
			expect(phase4.summariesError).toContain(phase1Fixtures.errors.storyStoreUnavailable.code);

			await phase4.getUsedForEvent("story-root", "2");
			expect(phase4.usedMemoriesError).toContain(phase1Fixtures.errors.storyStoreUnavailable.code);

			await phase4.previewRecall(phase4Fixtures.recallPreviewInput);
			expect(phase4.recallPreviewError).toContain(phase1Fixtures.errors.storyStoreUnavailable.code);
		},
	);
});
