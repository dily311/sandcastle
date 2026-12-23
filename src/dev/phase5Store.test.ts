import { describe, expect, it } from "vitest";
import {
	canonicalPairChannel,
	createMockTransport,
	fixtures,
	phase1Fixtures,
	phase5Fixtures,
} from "$/lib/ipc/transport";
import { evaluateRoutineAt, inQuietHours } from "$/lib/ipc/phase5Mock";
import { createPhase5Store, parseProactiveDeliverOutcome } from "./phase5Store.svelte";

describe("Phase 5 store & fixture-backed mock", () => {
	it("persists Era skin settings, validates customLabelsJson, and updates ReadView renderStyle", async () => {
		const transport = createMockTransport();
		const phase5 = createPhase5Store(transport);

		const badJson = await phase5.setEra({
			storyId: "story-root",
			eraSkin: "fantasy_scroll",
			customLabelsJson: "{not-json",
		});
		expect(badJson).toBeNull();
		expect(phase5.eraError).toContain("VALIDATION_ERROR");

		const saved = await phase5.setEra({
			storyId: "story-root",
			eraSkin: "fantasy_scroll",
			customLabelsJson: '{"dm":"Owl Post"}',
		});
		expect(saved).not.toBeNull();
		expect(saved?.eraSkin).toBe("fantasy_scroll");
		expect(saved?.customLabelsJson).toBe('{"dm":"Owl Post"}');

		const view = await phase5.getReadView("story-root", "person-me");
		expect(view?.eraSkin).toBe("fantasy_scroll");
		const dmItem = view?.chapters.flatMap(c => c.items).find(i => i.event.channel === "dm:person-yuna");
		expect(dmItem?.renderStyle).toBe("scroll");
	});

	it("enforces canonical pair channels and viewer-scoped thread lists & unread counts", async () => {
		const transport = createMockTransport();
		const phase5 = createPhase5Store(transport);

		// Deterministic order-independent canonical pair channel IDs
		const c1 = canonicalPairChannel("dm", "person-yuna", "person-me");
		const c2 = canonicalPairChannel("dm", "person-me", "person-yuna");
		expect(c1).toBe(c2);
		expect(c1).toMatch(/^dm:p_[0-9a-f]{24}$/);

		const minjiPair = canonicalPairChannel("dm", "person-minji", "person-me");
		expect(minjiPair).not.toBe(c1);

		// Mismatched canonical hash rejected
		const badCanon = await phase5.upsertThread({
			id: null,
			storyId: "story-root",
			channel: "dm:p_000000000000000000000000",
			surfaceKind: "dm",
			title: "Bad Canon",
			participantIds: ["person-me", "person-yuna"],
			muted: false,
		});
		expect(badCanon).toBeNull();
		expect(phase5.threadsError).toContain("VALIDATION_ERROR");

		// Upsert canonical DM thread for Minji <-> Me
		const minjiThread = await phase5.upsertThread({
			id: null,
			storyId: "story-root",
			channel: "dm:minji",
			surfaceKind: "dm",
			title: "Minji DM",
			participantIds: ["person-minji", "person-me"],
			muted: false,
		});
		expect(minjiThread?.channel).toBe(minjiPair);

		// Seeded Yuna DM is visible to person-me with unreadCount=1, NOT to person-minji
		const meThreads = await phase5.listThreads("story-root", "person-me");
		const yunaForMe = meThreads.find(t => t.id === "thread-dm-yuna");
		expect(yunaForMe).toBeDefined();
		expect(yunaForMe?.unreadCount).toBe(1);

		const minjiThreads = await phase5.listThreads("story-root", "person-minji");
		expect(minjiThreads.some(t => t.id === "thread-dm-yuna")).toBe(false);
		expect(minjiThreads.some(t => t.id === minjiThread?.id)).toBe(true);

		// Marking read progress for person-me clears unreadCount only for person-me
		const progress = await phase5.setProgress({
			storyId: "story-root",
			viewerId: "person-me",
			lastReadSeq: "2",
			chapterIndex: 0,
		});
		expect(progress?.lastReadSeq).toBe("2");
		const meAfter = await phase5.listThreads("story-root", "person-me");
		expect(meAfter.find(t => t.id === "thread-dm-yuna")?.unreadCount).toBe(0);
		expect(meAfter.find(t => t.id === "thread-dm-yuna")?.lastReadSeq).toBe("2");

		const yunaStillUnread = await phase5.listThreads("story-root", "person-yuna");
		expect(yunaStillUnread.find(t => t.id === "thread-dm-yuna")?.unreadCount).toBe(1);
	});

	it("runs S2 handoff preview (0-write), confirms neutral bridge event, and excludes unauthorized DMs", async () => {
		const transport = createMockTransport();
		const phase5 = createPhase5Store(transport);

		const beforeCount = (await transport.commands.storyTimelineV1("story-root", null, null, 100)).events.length;

		// Preview writes zero events
		const preview = await phase5.handoffToScene({
			storyId: "story-root",
			fromChannel: "dm:person-yuna",
			speakerIds: ["person-yuna"],
			audienceIds: ["person-me", "person-yuna"],
			targetPlace: "Alley Bookstore",
			summaryNote: null,
			maxBridgeEvents: 6,
			confirm: false,
		});
		expect(preview?.confirmed).toBe(false);
		expect(preview?.bridgeEvent).toBeNull();
		expect(preview?.previewEvents).toHaveLength(1);
		expect(preview?.handoffSummary).toBe("Transitioned from dm:person-yuna");
		const afterPreviewCount = (await transport.commands.storyTimelineV1("story-root", null, null, 100)).events.length;
		expect(afterPreviewCount).toBe(beforeCount);

		// Including person-minji excludes the Yuna-Me private DM event
		const filtered = await phase5.handoffToScene({
			storyId: "story-root",
			fromChannel: "dm:person-yuna",
			speakerIds: ["person-yuna"],
			audienceIds: ["person-me", "person-yuna", "person-minji"],
			targetPlace: "Alley Bookstore",
			summaryNote: null,
			maxBridgeEvents: 6,
			confirm: false,
		});
		expect(filtered?.previewEvents).toHaveLength(0);

		// Confirm writes a neutral transition event on scene (never copies private body text)
		const confirmed = await phase5.handoffToScene({
			storyId: "story-root",
			fromChannel: "dm:person-yuna",
			speakerIds: ["person-yuna"],
			audienceIds: ["person-me", "person-yuna"],
			targetPlace: "Alley Bookstore",
			summaryNote: null,
			maxBridgeEvents: 6,
			confirm: true,
		});
		expect(confirmed?.confirmed).toBe(true);
		expect(confirmed?.bridgeEvent?.channel).toBe("scene");
		expect(confirmed?.bridgeEvent?.kind).toBe("transition");
		expect(confirmed?.bridgeEvent?.body).toBe("Transitioned from dm:person-yuna");
		expect(confirmed?.bridgeEvent?.body).not.toContain("surprise scarf");
	});

	it("isolates S9 ReadView annotations per viewer, invalidates stale highlights on edit, and heals progress", async () => {
		const transport = createMockTransport();
		const phase5 = createPhase5Store(transport);

		// Minji cannot view or annotate Yuna's private DM event #2
		const minjiView = await phase5.getReadView("story-root", "person-minji");
		expect(minjiView?.chapters.flatMap(c => c.items).some(i => i.event.seq === "2")).toBe(false);

		const forbiddenAnn = await phase5.upsertAnnotation({
			id: null,
			storyId: "story-root",
			viewerId: "person-minji",
			eventSeq: "2",
			kind: "note",
			startOffset: null,
			endOffset: null,
			color: "blue",
			note: "Should fail",
		});
		expect(forbiddenAnn).toBeNull();
		expect(phase5.readViewError).toContain("VALIDATION_ERROR");

		// Valid highlight on event #1 by person-me
		const ann = await phase5.upsertAnnotation({
			id: null,
			storyId: "story-root",
			viewerId: "person-me",
			eventSeq: "1",
			kind: "highlight",
			startOffset: 0,
			endOffset: 5,
			color: "amber",
			note: "Opening words",
		});
		expect(ann).not.toBeNull();

		// Cross-viewer hijack with same id is rejected
		const hijack = await phase5.upsertAnnotation({
			id: ann!.id,
			storyId: "story-root",
			viewerId: "person-minji",
			eventSeq: "1",
			kind: "note",
			startOffset: null,
			endOffset: null,
			color: "red",
			note: "Hijack attempt",
		});
		expect(hijack).toBeNull();
		expect(phase5.readViewError).toContain("VALIDATION_ERROR");

		// Visible before edit; invalidated automatically after editBody bumps rev
		const viewBefore = await phase5.getReadView("story-root", "person-me");
		expect(viewBefore?.annotations.some(a => a.id === ann!.id)).toBe(true);

		await transport.commands.storyMutateEventV1({
			storyId: "story-root",
			seq: "1",
			mutation: { op: "editBody", body: "Edited scene opening body." },
		});
		const viewAfterEdit = await phase5.getReadView("story-root", "person-me");
		expect(viewAfterEdit?.annotations.some(a => a.id === ann!.id)).toBe(false);

		// Set progress to seq 2, soft-delete seq 2, verify ReadView clamps progress to surviving seq 1
		await phase5.setProgress({
			storyId: "story-root",
			viewerId: "person-me",
			lastReadSeq: "2",
			chapterIndex: 0,
		});
		await transport.commands.storyMutateEventV1({
			storyId: "story-root",
			seq: "2",
			mutation: { op: "softDelete" },
		});
		const healed = await phase5.getReadView("story-root", "person-me");
		expect(healed?.progress?.lastReadSeq).toBe("1");
	});

	it("evaluates S4 conservative routines (sleep > free) and quiet hours overnight wrap", async () => {
		const transport = createMockTransport();
		const phase5 = createPhase5Store(transport);

		const bad = await phase5.upsertRoutine({
			...phase5Fixtures.upsertRoutineInput,
			startMinute: 600,
			endMinute: 500,
		});
		expect(bad).toBeNull();
		expect(phase5.routineError).toContain("VALIDATION_ERROR");

		const sleepSaved = await phase5.upsertRoutine({
			id: null,
			storyId: "story-root",
			personId: "person-yuna",
			channelScope: "*",
			weekdayMask: 127,
			startMinute: 0,
			endMinute: 1440,
			status: "sleep",
			place: "Home",
			label: "All day sleep wildcard",
		});
		const freeSaved = await phase5.upsertRoutine({
			id: null,
			storyId: "story-root",
			personId: "person-yuna",
			channelScope: "dm:person-yuna",
			weekdayMask: 127,
			startMinute: 0,
			endMinute: 1440,
			status: "free",
			place: "Cafe",
			label: "Channel-specific free",
		});
		expect(sleepSaved).not.toBeNull();
		expect(freeSaved).not.toBeNull();

		const evaluated = evaluateRoutineAt(
			[
				{ ...freeSaved!, precedenceKey: "0001-free" },
				{ ...sleepSaved!, precedenceKey: "0002-sleep" },
			],
			BigInt(new Date(2026, 11, 20, 12, 0).getTime()),
			"dm:person-yuna",
		);
		expect(evaluated).toBe("sleep");

		// Quiet hours overnight wrap (23:00 -> 07:00)
		expect(inQuietHours(BigInt(new Date(2026, 11, 20, 23, 30).getTime()), 1380, 420)).toBe(true);
		expect(inQuietHours(BigInt(new Date(2026, 11, 20, 3, 15).getTime()), 1380, 420)).toBe(true);
		expect(inQuietHours(BigInt(new Date(2026, 11, 20, 12, 0).getTime()), 1380, 420)).toBe(false);
		expect(inQuietHours(BigInt(new Date(2026, 11, 20, 12, 0).getTime()), 600, 600)).toBe(false);
	});

	it("handles S12 policy, production override rejection, busy-wake coalescing, poll_due delivery, and cancel", async () => {
		const transport = createMockTransport();
		const phase5 = createPhase5Store(transport);
		await phase5.start();

		try {
			// Production IPC rejects nowRealMs / deterministicRollMilli overrides
			const overrideBlocked = await phase5.evaluateAndEnqueue({
				...phase5Fixtures.evaluateInput,
				channel: "dm:person-yuna",
				nowRealMs: "1766188800000",
			});
			expect(overrideBlocked).toBeNull();
			expect(phase5.scheduleError).toContain("VALIDATION_ERROR");

			// Unknown event cancel returns SCHEDULED_EVENT_NOT_FOUND
			const missingCancel = await phase5.cancelEvent("sched-missing");
			expect(missingCancel).toBeNull();
			expect(phase5.scheduleError).toContain(phase5Fixtures.errors.scheduledEventNotFound.code);

			// Enable policy with quiet hours disabled (0..0) and 0 cooldown
			const savedPolicy = await phase5.setProactivePolicy({
				storyId: "story-root",
				enabled: true,
				quietStartMinute: 0,
				quietEndMinute: 0,
				minCooldownMs: "0",
				busyDebounceMs: "60000",
				maxDailyProactive: 5,
				chattinessMilli: 800,
			});
			expect(savedPolicy?.enabled).toBe(true);

			// Busy-wake creates 1 row then coalesces repeated nudges
			const wake1 = await phase5.evaluateAndEnqueue({
				storyId: "story-root",
				mode: "busy_wake",
				channel: "dm:person-yuna",
				actorId: "person-yuna",
				audienceIds: ["person-me", "person-yuna"],
				profileId: "prof-fake-default",
				modelOverride: null,
				kind: "delayed_reply",
				nowRealMs: null,
				deterministicRollMilli: null,
			});
			expect(wake1?.decision).toBe("allowed_scheduled");
			expect(wake1?.scheduledEvent?.nudgeCount).toBe(1);

			const wake2 = await phase5.evaluateAndEnqueue({
				storyId: "story-root",
				mode: "busy_wake",
				channel: "dm:person-yuna",
				actorId: "person-yuna",
				audienceIds: ["person-me", "person-yuna"],
				profileId: "prof-fake-default",
				modelOverride: null,
				kind: "delayed_reply",
				nowRealMs: null,
				deterministicRollMilli: null,
			});
			expect(wake2?.decision).toBe("coalesced");
			expect(wake2?.scheduledEvent?.id).toBe(wake1?.scheduledEvent?.id);
			expect(wake2?.scheduledEvent?.nudgeCount).toBe(2);

			// Cancel the coalesced busy-wake event
			const cancelled = await phase5.cancelEvent(wake1!.scheduledEvent!.id);
			expect(cancelled?.status).toBe("cancelled");

			// Evaluate proactive enqueues a due event (realDueAtMs = now)
			const evalRes = await phase5.evaluateAndEnqueue({
				storyId: "story-root",
				mode: "evaluate_proactive",
				channel: "dm:person-yuna",
				actorId: "person-yuna",
				audienceIds: ["person-me", "person-yuna"],
				profileId: "prof-fake-default",
				modelOverride: null,
				kind: "proactive_dm",
				nowRealMs: null,
				deterministicRollMilli: null,
			});
			expect(evalRes?.decision).toBe("allowed_scheduled");

			// Poll due claims & dispatches proactive_deliver_v1 task(s)
			const poll = await phase5.evaluateAndEnqueue({
				storyId: "story-root",
				mode: "poll_due",
				channel: null,
				actorId: null,
				audienceIds: [],
				profileId: null,
				modelOverride: null,
				kind: null,
				nowRealMs: null,
				deterministicRollMilli: null,
			});
			expect(poll?.decision).toBe("dispatched");
			expect(poll?.submittedTasks.length).toBeGreaterThanOrEqual(1);

			const taskId = poll!.submittedTasks[0].task.id;
			const done = await phase5.waitForTaskCompletion(taskId);
			expect(done?.status).toBe("completed");
			const parsed = parseProactiveDeliverOutcome(done?.resultText);
			expect(parsed).not.toBeNull();
			expect(parsed?.status).toBe("delivered");
			expect(parsed?.deliveredEventSeq).not.toBeNull();
		} finally {
			phase5.destroy();
		}
	});

	it.each(["degraded", "initializationFailed"] as const)(
		"surfaces STORY_STORE_UNAVAILABLE in %s mode across Phase 5 commands",
		async phase => {
			const transport = createMockTransport({ health: fixtures.healthStates[phase] });
			const phase5 = createPhase5Store(transport);

			await phase5.listThreads("story-root", "person-me");
			expect(phase5.storyUnavailable).toBe(true);
			expect(phase5.threadsError).toContain(phase1Fixtures.errors.storyStoreUnavailable.code);

			await phase5.getReadView("story-root", "person-me");
			expect(phase5.readViewError).toContain(phase1Fixtures.errors.storyStoreUnavailable.code);

			await phase5.listEvents("story-root", true);
			expect(phase5.scheduleError).toContain(phase1Fixtures.errors.storyStoreUnavailable.code);
		},
	);
});
