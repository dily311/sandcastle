import { describe, expect, it } from "vitest";
import { createMockTransport, fixtures, phase1Fixtures, phase2Fixtures } from "$/lib/ipc/mockTransport";
import { createPhase1Store } from "./phase1Store.svelte";
import { createPhase2Store } from "./phase2Store.svelte";

describe("Phase 2 store & fixture-backed mock", () => {
	it("runs generateStartV1 end-to-end with streaming progress, idempotent dedup, committed outcome, and cacheDiagnostics", async () => {
		const transport = createMockTransport();
		const phase2 = createPhase2Store(transport);
		await phase2.start();

		try {
			const input = {
				requestId: "gen-happy-1",
				storyId: "story-root",
				channel: "scene",
				profileId: "prof-fake-default",
				modelOverride: "  ",
				speakerIds: ["person-yuna"],
				audienceIds: ["person-me", "person-yuna"],
				userMessageBody: "Meet you at the bookstore!",
				userActorId: "person-me",
				groupSecretFilter: false,
				temperatureMilli: 700,
				thinkingLevel: "low",
			};

			const started = await phase2.startGeneration(input);
			expect(started).not.toBeNull();
			expect(phase2.lastDeduplicated).toBe(false);

			// Identical requestId + payload deduplicates cleanly
			const deduped = await phase2.startGeneration(input);
			expect(deduped?.id).toBe(started!.id);
			expect(phase2.lastDeduplicated).toBe(true);

			const finished = await phase2.waitForCompletion(2000);
			expect(finished?.status).toBe("completed");
			expect(phase2.streamingText).toContain("[fake-v1]");
			expect(phase2.streamingText).toContain("Meet you at the bookstore!");
			expect(phase2.lastOutcome).not.toBeNull();
			expect(phase2.lastOutcome?.outcome).toBe("committed");
			if (phase2.lastOutcome?.outcome === "committed") {
				expect(phase2.lastOutcome.eventUid).toMatch(/^gen:/);
				expect(BigInt(phase2.lastOutcome.eventSeq)).toBeGreaterThan(2n);
			}

			// Verify timeline received both user message and assistant event
			const timeline = await transport.commands.storyTimelineV1("story-root", "scene", null, 20);
			expect(timeline.events.some(e => e.body === "Meet you at the bookstore!")).toBe(true);
			expect(timeline.events.some(e => e.body.includes("[fake-v1]"))).toBe(true);

			// Verify cache diagnostics recorded for story-root
			const diags = await phase2.refreshCacheDiagnostics("story-root", 10);
			expect(diags.length).toBeGreaterThanOrEqual(2);
			expect(diags[0].storyId).toBe("story-root");
			expect(diags[0].prefixTokens).toBeGreaterThan(0);
		} finally {
			phase2.destroy();
		}
	});

	it("rejects mismatched payload on duplicate requestId with TASK_IDEMPOTENCY_CONFLICT", async () => {
		const transport = createMockTransport();
		const phase2 = createPhase2Store(transport);
		await phase2.start();

		try {
			const first = await phase2.startGeneration({
				requestId: "gen-idem-1",
				storyId: "story-root",
				channel: "scene",
				profileId: "prof-fake-default",
				speakerIds: ["person-yuna"],
				audienceIds: ["person-me", "person-yuna"],
				userMessageBody: "First message",
				userActorId: "person-me",
				groupSecretFilter: false,
			});
			expect(first).not.toBeNull();

			const second = await phase2.startGeneration({
				requestId: "gen-idem-1",
				storyId: "story-root",
				channel: "scene",
				profileId: "prof-fake-default",
				speakerIds: ["person-yuna"],
				audienceIds: ["person-me", "person-yuna"],
				userMessageBody: "Different message",
				userActorId: "person-me",
				groupSecretFilter: false,
			});
			expect(second).toBeNull();
			expect(phase2.generateError).toContain(fixtures.errors.idempotencyConflict.code);
		} finally {
			phase2.destroy();
		}
	});

	it("handles heldDrafts lifecycle: commit_anyway, discard, already resolved, and not found", async () => {
		const transport = createMockTransport();
		const phase2 = createPhase2Store(transport);
		await phase2.start();

		try {
			// Seeded pending draft-001 exists initially
			const initialDrafts = await phase2.refreshHeldDrafts("story-root");
			expect(initialDrafts.some(d => d.id === "draft-001" && d.status === "pending")).toBe(true);

			// Commit draft-001 -> returns committedEvent and marks committed
			const committed = await phase2.resolveHeldDraft("draft-001", "commit_anyway");
			expect(committed).not.toBeNull();
			expect(committed?.draft.status).toBe("committed");
			expect(committed?.committedEvent).not.toBeNull();
			expect(committed?.committedEvent?.uid).toBe("draft:draft-001");

			// Resolving again fails with HELD_DRAFT_ALREADY_RESOLVED
			const retry = await phase2.resolveHeldDraft("draft-001", "discard");
			expect(retry).toBeNull();
			expect(phase2.draftsError).toContain(phase2Fixtures.errors.heldDraftAlreadyResolved.code);

			// Unknown draft fails with HELD_DRAFT_NOT_FOUND
			const missing = await phase2.resolveHeldDraft("draft-nonexistent", "discard");
			expect(missing).toBeNull();
			expect(phase2.draftsError).toContain(phase2Fixtures.errors.heldDraftNotFound.code);

			// Simulate conflict generation -> produces a new pending held draft
			await phase2.startGeneration({
				requestId: "gen-conflict-1",
				storyId: "story-root",
				channel: "scene",
				profileId: "prof-fake-default",
				speakerIds: ["person-yuna"],
				audienceIds: ["person-me", "person-yuna"],
				userMessageBody: "Trigger [conflict] now",
				userActorId: "person-me",
				groupSecretFilter: false,
			});
			const done = await phase2.waitForCompletion(2000);
			expect(done?.status).toBe("completed");
			expect(phase2.lastOutcome?.outcome).toBe("heldDraft");

			const conflictDraftId = phase2.lastOutcome?.outcome === "heldDraft" ? phase2.lastOutcome.draftId : "";
			expect(conflictDraftId).toBeTruthy();

			// Discard the new draft -> committedEvent is null
			const discarded = await phase2.resolveHeldDraft(conflictDraftId, "discard");
			expect(discarded?.draft.status).toBe("discarded");
			expect(discarded?.committedEvent).toBeNull();
		} finally {
			phase2.destroy();
		}
	});

	it("enforces SECRET_MISSING on vertex providerListModelsV1 until secret is set, and PROVIDER_PROFILE_NOT_FOUND on unknown", async () => {
		const transport = createMockTransport();
		const phase1 = createPhase1Store(transport);
		const phase2 = createPhase2Store(transport);

		// Fake profile lists fake-v1 without a secret
		const fakeModels = await phase2.listModels("prof-fake-default");
		expect(fakeModels).toEqual(["fake-v1"]);

		// Unknown profile rejects with PROVIDER_PROFILE_NOT_FOUND
		const unknown = await phase2.listModels("prof-missing");
		expect(unknown).toBeNull();
		expect(phase2.modelsError).toContain("PROVIDER_PROFILE_NOT_FOUND");

		// Upsert Vertex gemini-3.8-flash profile without secret
		const vertex = await phase1.upsertProfile({
			id: "prof-vertex-38flash",
			name: "Vertex AI Gemini 3.8 Flash",
			providerKind: "vertex",
			baseUrl: "global",
			defaultModel: "gemini-3.8-flash",
			maxContextTokens: 1048576,
			maxOutputTokens: 8192,
			enabled: true,
		});
		expect(vertex?.id).toBe("prof-vertex-38flash");

		// Before secret -> SECRET_MISSING
		const before = await phase2.listModels("prof-vertex-38flash");
		expect(before).toBeNull();
		expect(phase2.modelsError).toContain(phase2Fixtures.errors.secretMissing.code);

		// Set secret -> never stored in phase2 store; models now include gemini-3.8-flash
		const secretSentinel = "{\"type\":\"service_account\",\"private_key\":\"redacted-test\"}";
		await phase1.setSecret("prof-vertex-38flash", secretSentinel);
		const after = await phase2.listModels("prof-vertex-38flash");
		expect(after).toEqual(["gemini-3.8-flash", "gemini-2.5-flash"]);
		expect(JSON.stringify(phase2.models)).not.toContain(secretSentinel);
	});

	it.each(["degraded", "initializationFailed"] as const)(
		"surfaces STORY_STORE_UNAVAILABLE in %s mode across Phase 2 commands",
		async phase => {
			const transport = createMockTransport({ health: fixtures.healthStates[phase] });
			const phase2 = createPhase2Store(transport);
			try {
				const started = await phase2.startGeneration({
					requestId: "gen-degraded-1",
					storyId: "story-root",
					channel: "scene",
					profileId: "prof-fake-default",
					speakerIds: ["person-yuna"],
					audienceIds: ["person-me", "person-yuna"],
					groupSecretFilter: false,
				});
				expect(started).toBeNull();
				expect(phase2.storyUnavailable).toBe(true);
				expect(phase2.generateError).toContain(phase1Fixtures.errors.storyStoreUnavailable.code);

				await phase2.refreshHeldDrafts("story-root");
				expect(phase2.draftsError).toContain(phase1Fixtures.errors.storyStoreUnavailable.code);

				await phase2.resolveHeldDraft("draft-001", "discard");
				expect(phase2.draftsError).toContain(phase1Fixtures.errors.storyStoreUnavailable.code);

				await phase2.refreshCacheDiagnostics("story-root", 10);
				expect(phase2.diagError).toContain(phase1Fixtures.errors.storyStoreUnavailable.code);

				await phase2.listModels("prof-fake-default");
				expect(phase2.modelsError).toContain(phase1Fixtures.errors.storyStoreUnavailable.code);
			} finally {
				phase2.destroy();
			}
		},
	);
});
