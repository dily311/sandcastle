import { describe, expect, it, vi } from "vitest";
import { createMockTransport, fixtures, phase1Fixtures } from "$/lib/ipc/transport";
import { createPhase1Store } from "./phase1Store.svelte";

describe("Phase 1 store & fixture-backed mock", () => {
	it("handles Story, Person, Append, CoW Fork, Mutate, Search, Clock, and SoftDelete", async () => {
		const transport = createMockTransport();
		const store = createPhase1Store(transport);

		await store.refreshStoryState("story-root");
		expect(store.people).toHaveLength(3);
		expect(store.stories).toHaveLength(2);
		expect(store.timeline?.events).toHaveLength(2);

		// Create person & story with whitespace-only optional IDs normalized to null
		const createPersonSpy = vi.spyOn(transport.commands, "storyCreatePersonV1");
		const createdPerson = await store.createPerson({ id: "   ", kind: "cast", name: "Sora" });
		expect(createdPerson).not.toBeNull();
		expect(createPersonSpy).toHaveBeenCalledWith(expect.objectContaining({ id: null, name: "Sora" }));

		const createdStory = await store.createStory({
			id: "  ",
			title: "Rainy Sunday",
			personaId: "  ",
			clockDriver: "manual",
			initialClockAtMs: "1766210400000",
		});
		expect(createdStory).not.toBeNull();
		expect(createdStory?.personaId).toBeNull();

		// Switch back to story-root, append event #3, fork at seq 2, mutate seq 2 on root -> fork keeps pre-mutation body!
		const ev3 = await store.appendEvent({
			storyId: "story-root",
			channel: "scene",
			kind: "message",
			actorId: "person-me",
			body: "Buying hot cocoa now.",
			audienceIds: ["person-me", "person-yuna"],
		});
		expect(ev3?.seq).toBe("3");

		// Fork out of range rejects with FORK_SEQ_OUT_OF_RANGE
		const badFork = await store.forkStory({ parentStoryId: "story-root", forkSeq: "99", title: "Invalid" });
		expect(badFork).toBeNull();
		expect(store.storyError).toContain(phase1Fixtures.errors.forkSeqOutOfRange.code);

		// Valid fork at seq 2
		const fork = await store.forkStory({ parentStoryId: "story-root", forkSeq: "2", title: "Forked at 2" });
		expect(fork).not.toBeNull();
		expect(fork?.forkSeq).toBe("2");

		// Mutate event #2 on parent story-root -> CoW snapshot shields fork
		const mutated = await store.mutateEvent({
			storyId: "story-root",
			seq: "2",
			mutation: { op: "editBody", body: "Edited on root only" },
		});
		expect(mutated?.body).toBe("Edited on root only");

		const forkTimeline = await transport.commands.storyTimelineV1(fork!.id, null, null, 50);
		const forkEv2 = forkTimeline.events.find(e => e.seq === "2");
		expect(forkEv2?.body).toContain("Minji's surprise scarf");

		// Search hits active body and excludes purged event
		const hits = await store.searchEvents("cocoa", "story-root");
		expect(hits).toHaveLength(1);
		await store.mutateEvent({ storyId: "story-root", seq: "3", mutation: { op: "purge" } });
		const afterPurge = await store.searchEvents("cocoa", "story-root");
		expect(afterPurge).toHaveLength(0);

		// Clock update
		const clock = await store.setClock({
			storyId: "story-root",
			driver: "realtime",
			clockAtMs: "1766210400000",
			paused: false,
			storyCapHours: 12,
		});
		expect(clock?.driver).toBe("realtime");
		expect(clock?.storyCapHours).toBe(12);

		// Soft delete person hides them unless includeDeleted=true
		const deleted = await store.softDelete("person", createdPerson!.id);
		expect(deleted?.targetIds).toEqual([createdPerson!.id]);
		expect(store.people.some(p => p.id === createdPerson!.id)).toBe(false);
		store.includeDeleted = true;
		await store.refreshStoryState();
		expect(store.people.some(p => p.id === createdPerson!.id && p.deletedAtMs !== null)).toBe(true);
	});

	it("enforces zero-leak groupSecretFilter and branch-explicit memory mutations", async () => {
		const transport = createMockTransport();
		const store = createPhase1Store(transport);
		await store.refreshStoryState("story-root");

		// Single-speaker mode returns Yuna's belief with private detail
		store.memoryViewerFilter = "person-yuna";
		store.groupSecretFilter = false;
		const single = await store.refreshMemory("story-root");
		expect(single?.beliefs).toHaveLength(1);
		expect(single?.beliefs[0].detail).toContain("surprise red scarf");
		expect(single?.sharedBeliefs).toHaveLength(0);

		// Group secret filter mode returns ZERO beliefs and ZERO-LEAK sharedBeliefs
		store.memoryViewerFilter = "person-yuna, person-minji";
		store.groupSecretFilter = true;
		const grouped = await store.refreshMemory("story-root");
		expect(grouped?.beliefs).toEqual([]);
		expect(grouped?.sharedBeliefs).toEqual([
			{
				topicKey: "bookstore_time",
				value: "5pm",
				speakerIds: ["person-yuna", "person-minji"],
			},
		]);
		const projected = grouped!.sharedBeliefs[0] as Record<string, unknown>;
		expect("detail" in projected).toBe(false);
		expect("sourceKind" in projected).toBe(false);
		expect("originFactId" in projected).toBe(false);
		expect("originSeq" in projected).toBe(false);

		// Upsert short-term, world fact, and belief
		const note = await store.upsertShortTerm({
			storyId: "story-root",
			kind: "intent",
			noteKey: "coffee_order",
			body: "Order oat latte",
			originSeq: "1",
			witnessIds: ["person-me", "person-yuna"],
		});
		expect(note?.id).toBeTruthy();

		const fact = await store.upsertWorldFact({
			storyId: "story-root",
			kind: "item",
			factKey: "umbrella",
			title: "Blue umbrella",
			detail: "Left by door",
			originSeq: "1",
		});
		expect(fact?.status).toBe("ongoing");

		const belief = await store.upsertBelief({
			storyId: "story-root",
			ownerId: "person-minji",
			topicKey: "umbrella_loc",
			value: "door",
			detail: "Saw it leaving",
			sourceKind: "witnessed",
			originSeq: "1",
			isPrivate: true,
		});
		expect(belief?.isPrivate).toBe(true);

		// Mutating origin event #2 invalidates wf-1 on story-root; pinning MUST NOT resurrect it!
		await store.mutateEvent({
			storyId: "story-root",
			seq: "2",
			mutation: { op: "editBody", body: "Meeting moved to 6pm" },
		});
		const pinnedStale = await store.mutateMemoryItem("story-root", "world_fact", "wf-1", { action: "pin" });
		expect(pinnedStale?.pinned).toBe(true);
		expect(pinnedStale?.effectiveStatus).toBe("stale");

		// Explicit Edit sets userOverride=true and restores ongoing status on story-fork-b without mutating root
		const edited = await store.mutateMemoryItem("story-root", "world_fact", pinnedStale!.newItemId, {
			action: "edit",
			text: "Confirmed 6pm",
		});
		expect(edited?.userOverride).toBe(true);
		expect(edited?.effectiveStatus).toBe("ongoing");

		// Private belief must NEVER leak into groupSecretFilter sharedBeliefs
		store.memoryViewerFilter = "person-yuna, person-minji";
		store.groupSecretFilter = true;
		const recheck = await store.refreshMemory("story-root");
		expect(recheck?.beliefs).toEqual([]);
		expect(recheck?.sharedBeliefs.some(b => b.topicKey === "umbrella_loc")).toBe(false);
	});

	it("handles provider baseUrl default, zero-echo secret status, budget policy, and 4-bucket S7-C planner", async () => {
		const transport = createMockTransport();
		const store = createPhase1Store(transport);
		await store.refreshProviderState();

		expect(store.profiles).toHaveLength(1);
		expect(store.profiles[0].hasSecret).toBe(false);

		// Upsert profile with empty baseUrl
		const saved = await store.upsertProfile({
			id: "  ",
			name: "OpenAI Test",
			providerKind: "openai",
			baseUrl: "   ",
			defaultModel: "gpt-4o-mini",
			maxContextTokens: 32768,
			maxOutputTokens: 4096,
			enabled: true,
		});
		expect(saved).not.toBeNull();
		expect(saved?.baseUrl).toBe("");
		expect(saved?.hasSecret).toBe(false);

		// Set and clear secret; raw secret MUST NOT appear in profile, status, or notice
		const secretSentinel = "sk-super-secret-value-999";
		const setRes = await store.setSecret(saved!.id, secretSentinel);
		expect(setRes).toEqual({ profileId: saved!.id, hasSecret: true });
		expect(JSON.stringify(store.profiles)).not.toContain(secretSentinel);
		expect(JSON.stringify(store.lastSecretStatus)).not.toContain(secretSentinel);
		expect(store.providerNotice).not.toContain(secretSentinel);

		const clearRes = await store.setSecret(saved!.id, "   ");
		expect(clearRes).toEqual({ profileId: saved!.id, hasSecret: false });

		// Budget policy update with empty monthly limit normalized to null
		const policy = await store.setBudgetPolicy({
			autoPaidEnabled: true,
			dailyLimitMicrousd: "1000000",
			monthlyLimitMicrousd: "  ",
		});
		expect(policy?.autoPaidEnabled).toBe(true);
		expect(policy?.dailyLimitMicrousd).toBe("1000000");
		expect(policy?.monthlyLimitMicrousd).toBeNull();

		// 4-bucket context plan matches golden fixture math exactly
		const plan = await store.planContext({
			maxContextTokens: 32768,
			maxOutputTokens: 4096,
			staticSystemTokens: 800,
			currentUserInputTokens: 400,
			pinnedMemoryTokens: 500,
			activeShortTermTokens: 500,
			recentKTokens: 1000,
		});
		expect(plan).toEqual(phase1Fixtures.contextPlan);
		expect(store.contextPlanError).toBe("");

		// S7-C hard stop when mandatory + pinned > available
		const exceeded = await store.planContext({
			maxContextTokens: 4096,
			maxOutputTokens: 2048,
			staticSystemTokens: 1000,
			currentUserInputTokens: 600,
			pinnedMemoryTokens: 500,
			activeShortTermTokens: 0,
			recentKTokens: 0,
		});
		expect(exceeded).toBeNull();
		expect(store.contextPlan).toBeNull();
		expect(store.contextPlanError).toContain(phase1Fixtures.errors.contextLimitExceeded.code);
	});

	it.each(["degraded", "initializationFailed"] as const)(
		"surfaces STORY_STORE_UNAVAILABLE in %s mode across Story, Memory, and Provider commands",
		async phase => {
			const transport = createMockTransport({ health: fixtures.healthStates[phase] });
			const store = createPhase1Store(transport);

			await store.refreshStoryState("story-root");
			expect(store.storyUnavailable).toBe(true);
			expect(store.storyError).toContain(phase1Fixtures.errors.storyStoreUnavailable.code);

			await store.refreshMemory("story-root");
			expect(store.memoryError).toContain(phase1Fixtures.errors.storyStoreUnavailable.code);

			await store.refreshProviderState();
			expect(store.providerError).toContain(phase1Fixtures.errors.storyStoreUnavailable.code);
		},
	);
});
