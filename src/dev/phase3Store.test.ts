import { describe, expect, it } from "vitest";
import { createMockTransport, fixtures, phase1Fixtures, phase3Fixtures } from "$/lib/ipc/mockTransport";
import { bytesToBase64, createPhase3Store } from "./phase3Store.svelte";

describe("Phase 3 store & fixture-backed mock", () => {
	it("imports SillyTavern V2 character cards, presets, lorebooks, regex scripts, and rejects invalid payloads", async () => {
		const transport = createMockTransport();
		const phase3 = createPhase3Store(transport);

		// Golden V2 character card import
		const charRes = await phase3.importTavernAsset(phase3Fixtures.tavernImportInput);
		expect(charRes).not.toBeNull();
		expect(charRes?.detectedKind).toBe("character");
		expect(charRes?.createdPerson?.name).toBe("Yuna");
		expect(charRes?.alternateGreetingCount).toBe(1);

		// Verify imported person exists in story people list
		const people = await transport.commands.storyListPeopleV1(false);
		expect(people.some(p => p.id === charRes?.createdPerson?.id)).toBe(true);

		// Preset import
		const presetJson = JSON.stringify({
			name: "Imported Preset",
			extensions: { regex_scripts: [{ scriptName: "Mailbox", findRegex: "우편함", placement: [2] }] },
			prompts: [{ identifier: "main", name: "Main", role: "system", content: "Stay in character.", enabled: true }],
			temperature: 0.8,
		});
		const presetRes = await phase3.importTavernAsset({
			fileName: "preset.json",
			payloadBase64: bytesToBase64(new TextEncoder().encode(presetJson)),
			scope: "global",
			scopeId: null,
		});
		expect(presetRes?.detectedKind).toBe("preset");
		expect(presetRes?.createdItems).toHaveLength(1);
		expect(JSON.parse(presetRes!.createdItems[0].dataJson)).toMatchObject({ regexEnabled: true, regexScripts: [{ scriptName: "Mailbox" }] });

		// Lorebook import
		const loreJson = JSON.stringify({
			name: "Imported Lorebook",
			entries: {
				"0": { uid: "0", keys: ["rain"], content: "It always rains on Fridays.", constant: false, enabled: true },
			},
		});
		const loreRes = await phase3.importTavernAsset({
			fileName: "lore.json",
			payloadBase64: bytesToBase64(new TextEncoder().encode(loreJson)),
			scope: "global",
			scopeId: null,
		});
		expect(loreRes?.detectedKind).toBe("lorebook");
		expect(loreRes?.createdItems).toHaveLength(1);

		// Regex script import
		const regexJson = JSON.stringify({
			scriptName: "Trim Foo",
			findRegex: "/foo/g",
			replaceString: "bar",
			placement: ["ai_output"],
			disabled: false,
		});
		const regexRes = await phase3.importTavernAsset({
			fileName: "regex.json",
			payloadBase64: bytesToBase64(new TextEncoder().encode(regexJson)),
			scope: "global",
			scopeId: null,
		});
		expect(regexRes?.detectedKind).toBe("regex");
		expect(regexRes?.createdItems).toHaveLength(1);

		// Invalid base64 -> TAVERN_PARSE_ERROR
		const badBase64 = await phase3.importTavernAsset({
			fileName: "bad.json",
			payloadBase64: "!!!not-base64!!!",
			scope: null,
			scopeId: null,
		});
		expect(badBase64).toBeNull();
		expect(phase3.importError).toContain(phase3Fixtures.errors.tavernParseError.code);

		// Valid base64 but invalid JSON -> TAVERN_PARSE_ERROR
		const badJson = await phase3.importTavernAsset({
			fileName: "bad.json",
			payloadBase64: bytesToBase64(new TextEncoder().encode("{not valid json")),
			scope: null,
			scopeId: null,
		});
		expect(badJson).toBeNull();
		expect(phase3.importError).toContain(phase3Fixtures.errors.tavernParseError.code);
	});

	it("manages library items (list, kind filter, upsert, soft delete, not found) and story binding with fallbackPresetUsed", async () => {
		const transport = createMockTransport();
		const phase3 = createPhase3Store(transport);

		// Initial list has 3 fixture items
		const all = await phase3.refreshLibrary(null, false);
		expect(all).toHaveLength(3);

		// Kind filter
		const presets = await phase3.refreshLibrary("preset", false);
		expect(presets).toHaveLength(1);
		expect(presets[0].id).toBe("lib-preset-default");

		// Upsert new lorebook
		const created = await phase3.upsertLibraryItem(phase3Fixtures.upsertInput);
		expect(created).not.toBeNull();
		expect(created?.name).toBe("City Lore");

		// Update existing item
		const updated = await phase3.upsertLibraryItem({
			...phase3Fixtures.upsertInput,
			id: created!.id,
			name: "City Lore Updated",
			enabled: false,
		});
		expect(updated?.id).toBe(created!.id);
		expect(updated?.name).toBe("City Lore Updated");
		expect(updated?.enabled).toBe(false);

		// Bind story-root to default preset + created lorebook -> bumps cacheEpoch
		const beforeBind = await phase3.getStoryBinding("story-root");
		expect(beforeBind?.fallbackPresetUsed).toBe(false);
		const epochBefore = BigInt(beforeBind!.cacheEpoch);

		const bound = await phase3.bindStoryLibrary({
			storyId: "story-root",
			presetId: "lib-preset-default",
			lorebookIds: ["lib-lore-bookstore", created!.id],
		});
		expect(bound).not.toBeNull();
		expect(bound?.presetId).toBe("lib-preset-default");
		expect(bound?.fallbackPresetUsed).toBe(false);
		expect(BigInt(bound!.cacheEpoch)).toBe(epochBefore + 1n);

		// Soft-delete the bound preset -> binding detects fallbackPresetUsed: true
		const deleted = await phase3.softDeleteLibraryItem("lib-preset-default");
		expect(deleted).toBe(true);

		const afterDeleteBinding = await phase3.getStoryBinding("story-root");
		expect(afterDeleteBinding?.fallbackPresetUsed).toBe(true);
		expect(afterDeleteBinding?.presetId).toBeNull();

		// Deleting again -> LIBRARY_ITEM_NOT_FOUND
		const deleteAgain = await phase3.softDeleteLibraryItem("lib-preset-default");
		expect(deleteAgain).toBe(false);
		expect(phase3.libraryError).toContain(phase3Fixtures.errors.libraryItemNotFound.code);

		// includeDeleted=true surfaces the deleted preset
		const withDeleted = await phase3.refreshLibrary("preset", true);
		expect(withDeleted.some(i => i.id === "lib-preset-default" && i.deletedAtMs !== null)).toBe(true);
	});

	it("creates stories with greeting + alternate swipes, switches swipes, bumps cacheEpoch, and rejects SWIPE_NOT_FOUND", async () => {
		const transport = createMockTransport();
		const phase3 = createPhase3Store(transport);

		const timeline = await phase3.createStoryWithGreeting(phase3Fixtures.createWithGreetingInput);
		expect(timeline).not.toBeNull();
		const storyId = timeline!.story.id;
		const initialEpoch = BigInt(timeline!.story.cacheEpoch);
		expect(timeline!.events).toHaveLength(1);
		expect(timeline!.events[0].body).toBe("Welcome to the bookstore!");

		// Switch to alternate swipe index 1
		const swiped = await phase3.selectSwipe(storyId, timeline!.events[0].seq, 1);
		expect(swiped).not.toBeNull();
		expect(swiped?.body).toBe("Rainy evening, isn't it?");
		expect(JSON.parse(swiped!.metaJson).activeSwipeIndex).toBe(1);

		const afterTimeline = await transport.commands.storyTimelineV1(storyId, null, null, 10);
		expect(afterTimeline.events[0].body).toBe("Rainy evening, isn't it?");
		expect(BigInt(afterTimeline.story.cacheEpoch)).toBe(initialEpoch + 1n);

		// Out-of-range swipe -> SWIPE_NOT_FOUND
		const badSwipe = await phase3.selectSwipe(storyId, timeline!.events[0].seq, 99);
		expect(badSwipe).toBeNull();
		expect(phase3.swipeError).toContain(phase3Fixtures.errors.swipeNotFound.code);

		// Missing event seq -> SWIPE_NOT_FOUND
		const missingSeq = await phase3.selectSwipe(storyId, "999", 0);
		expect(missingSeq).toBeNull();
		expect(phase3.swipeError).toContain(phase3Fixtures.errors.swipeNotFound.code);
	});

	it("previews regex rules with <think> lint stripping matching golden fixture", async () => {
		const transport = createMockTransport();
		const phase3 = createPhase3Store(transport);

		const withLint = await phase3.previewRegex(phase3Fixtures.regexPreviewInput);
		expect(withLint).toEqual(phase3Fixtures.regexPreviewResult);

		const withoutLint = await phase3.previewRegex({
			...phase3Fixtures.regexPreviewInput,
			applyResponseLint: false,
		});
		expect(withoutLint?.outputText).toBe("<think>internal plan</think>Hello !");
		expect(withoutLint?.appliedRuleCount).toBe(1);
	});

	it("executes 0-write prompt preview with deterministic prefixHash, lore counts, and fallbackPresetUsed", async () => {
		const transport = createMockTransport();
		const phase3 = createPhase3Store(transport);

		const beforeTimeline = await transport.commands.storyTimelineV1("story-root", null, null, 50);
		const beforeTasks = await transport.commands.taskSnapshotV1();
		const beforeDiags = await transport.commands.generateListCacheDiagnosticsV1("story-root", 50);

		const previewInput = {
			requestId: "preview-zero-write-1",
			storyId: "story-root",
			channel: "scene",
			profileId: "prof-fake-default",
			modelOverride: null,
			speakerIds: ["person-yuna"],
			audienceIds: ["person-me", "person-yuna"],
			userMessageBody: "Let's check the bookstore in the rain.",
			userActorId: "person-me",
			groupSecretFilter: false,
			temperatureMilli: 700,
			thinkingLevel: "low",
		};

		const preview1 = await phase3.previewPrompt(previewInput);
		const preview2 = await phase3.previewPrompt(previewInput);
		expect(preview1).not.toBeNull();
		expect(preview1?.prefixHash).toBe(preview2?.prefixHash);
		expect(preview1?.fallbackPresetUsed).toBe(false);
		expect(preview1?.triggeredConstantLoreCount).toBe(1);
		expect(preview1?.triggeredKeywordLoreCount).toBe(1);
		expect(preview1?.zone1HistoryCount).toBe(beforeTimeline.events.length);

		// Confirm 0 writes occurred
		const afterTimeline = await transport.commands.storyTimelineV1("story-root", null, null, 50);
		const afterTasks = await transport.commands.taskSnapshotV1();
		const afterDiags = await transport.commands.generateListCacheDiagnosticsV1("story-root", 50);
		expect(afterTimeline.events).toHaveLength(beforeTimeline.events.length);
		expect(afterTasks.tasks).toHaveLength(beforeTasks.tasks.length);
		expect(afterDiags).toHaveLength(beforeDiags.length);

		const book = await transport.commands.libraryUpsertV1({
			kind: "lorebook", name: "Weather", scope: "global", enabled: true, sortOrder: 0,
			dataJson: JSON.stringify({ entries: {
				0: { key: [...Array.from({ length: 200 }, (_, i) => "/^pier-" + i + "$/"), "/RAIN/i"], selective: true, keysecondary: ["/book(store)?/"], content: "wet" },
				1: { keys: ["/RAIN/"], content: "uppercase" },
				2: { keys: ["/(/"], content: "bad pattern" },
			} }),
		});
		await transport.commands.storyBindLibraryV1({ ...phase3Fixtures.bindInput, lorebookIds: [book.id] });
		const lore = await phase3.previewPrompt(previewInput);
		expect(lore?.triggeredKeywordLoreCount).toBe(1);
		expect(lore?.loreReport).toEqual({ skipped: 1, examples: [{ book: "Weather", entry: "2", reason: "invalid" }] });
		const oversized = await phase3.previewPrompt({ ...previewInput, userMessageBody: "비".repeat(90_000) + "RAIN" });
		expect(oversized?.loreReport?.examples).toContainEqual({ book: "Weather", entry: "1", reason: "limit" });
		expect((await phase3.previewPrompt({ ...previewInput, userMessageBody: "A quiet evening." }))?.triggeredKeywordLoreCount).toBe(0);

		// Soft-delete preset -> prompt preview reports fallbackPresetUsed: true and changes prefixHash
		await phase3.softDeleteLibraryItem("lib-preset-default");
		const fallbackPreview = await phase3.previewPrompt(previewInput);
		expect(fallbackPreview?.fallbackPresetUsed).toBe(true);
		expect(fallbackPreview?.prefixHash).not.toBe(preview1?.prefixHash);
	});

	it.each(["degraded", "initializationFailed"] as const)(
		"surfaces STORY_STORE_UNAVAILABLE in %s mode across Phase 3 commands",
		async phase => {
			const transport = createMockTransport({ health: fixtures.healthStates[phase] });
			const phase3 = createPhase3Store(transport);

			await phase3.refreshLibrary(null, false);
			expect(phase3.storyUnavailable).toBe(true);
			expect(phase3.libraryError).toContain(phase1Fixtures.errors.storyStoreUnavailable.code);

			await phase3.importTavernAsset(phase3Fixtures.tavernImportInput);
			expect(phase3.importError).toContain(phase1Fixtures.errors.storyStoreUnavailable.code);

			await phase3.getStoryBinding("story-root");
			expect(phase3.bindingError).toContain(phase1Fixtures.errors.storyStoreUnavailable.code);

			await phase3.previewRegex(phase3Fixtures.regexPreviewInput);
			expect(phase3.regexError).toContain(phase1Fixtures.errors.storyStoreUnavailable.code);

			await phase3.previewPrompt({
				requestId: "preview-degraded",
				storyId: "story-root",
				channel: "scene",
				profileId: "prof-fake-default",
				speakerIds: ["person-yuna"],
				audienceIds: ["person-me", "person-yuna"],
				groupSecretFilter: false,
			});
			expect(phase3.promptPreviewError).toContain(phase1Fixtures.errors.storyStoreUnavailable.code);
		},
	);
});
