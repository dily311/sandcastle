import { afterEach, describe, expect, it, vi } from "vitest";
import type { DetectedRegexStatusPanelV1 } from "$/lib/bindings";
import { createMockTransport } from "$/lib/ipc/mockTransport";
import { toasts } from "$/ui/notices.svelte";
import { createImports } from "./imports.svelte";

const candidate = (itemId: string, scriptIndex = 0): DetectedRegexStatusPanelV1 => ({
	itemId,
	scriptIndex,
	sourceHash: `hash-${itemId}-${scriptIndex}`,
	name: "상태창 정규식",
	eligibility: "automatic",
	variableCount: 2,
	alreadyConverted: false,
});

afterEach(() => {
	toasts.length = 0;
});

describe("createImports 정규식 상태창 감지", () => {
	it("단일 파일과 아카이브에서 생성된 정규식 ID를 중복 제거해 일괄 감지한다", async () => {
		const transport = createMockTransport();
		vi.spyOn(transport.commands, "tavernPreviewV1").mockResolvedValue([]);
		const reload = vi.fn(async () => {});
		vi.spyOn(transport.commands, "tavernImportV1").mockResolvedValue({
			detectedKind: "character",
			alternateGreetingCount: 0, warnings: [],
			createdPerson: {
				id: "person-card",
				kind: "character",
				name: "하루",
				cardJson: "{}",
				metaJson: "{}",
				createdAtMs: "0",
				updatedAtMs: "0",
				deletedAtMs: null,
			},
			createdItems: [
				{
					id: "regex-1",
					kind: "regex",
					name: "Status",
					scope: "character",
					scopeId: "person-card",
					enabled: true,
					sortOrder: 0,
					dataJson: "[]",
					rawJson: "{}",
					createdAtMs: "0",
					updatedAtMs: "0",
					deletedAtMs: null,
				},
				{
					id: "lore-1",
					kind: "lorebook",
					name: "Lore",
					scope: "character",
					scopeId: "person-card",
					enabled: true,
					sortOrder: 0,
					dataJson: "{}",
					rawJson: "{}",
					createdAtMs: "0",
					updatedAtMs: "0",
					deletedAtMs: null,
				},
			],
		});
		vi.spyOn(transport.commands, "tavernImportArchiveCheckedV1").mockResolvedValue({
			kind: "charx",
			createdPersonIds: ["person-charx"],
			createdRegexItemIds: ["regex-1", "regex-2"],
			createdStoryIds: [],
			counts: {
				characters: 1,
				personas: 0,
				images: 0,
				chats: 0,
				lorebooks: 0,
				presets: 0,
				regexSets: 1,
				quickReplies: 0,
				warnings: [],
			},
		});
		const detect = vi
			.spyOn(transport.commands, "regexDetectStatusPanelsV1")
			.mockResolvedValue([candidate("regex-1", 0), candidate("regex-2", 1)]);

		const imports = createImports(transport, reload);
		const report = await imports.run(false, [
			new File(['{"spec":"chara_card_v3"}'], "haru.json", { type: "application/json" }),
			new File(["PK"], "bundle.charx", { type: "application/zip" }),
		]);

		expect(detect).toHaveBeenCalledTimes(1);
		expect(detect).toHaveBeenCalledWith(["regex-1", "regex-2"]);
		expect(reload).toHaveBeenCalledTimes(1);
		expect(report?.regexItemIds).toEqual(["regex-1", "regex-2"]);
		expect(report?.statusCandidates).toHaveLength(2);
		expect(imports.report?.statusCandidates).toHaveLength(2);
	});

	it("quiet=true라도 상태창 후보가 감지되면 결과 대화상자 보고서를 숨기지 않는다", async () => {
		const transport = createMockTransport();
		vi.spyOn(transport.commands, "tavernPreviewV1").mockResolvedValue([]);
		const reload = vi.fn(async () => {});
		vi.spyOn(transport.commands, "tavernImportV1").mockResolvedValue({
			detectedKind: "character",
			alternateGreetingCount: 0, warnings: [],
			createdPerson: {
				id: "person-one",
				kind: "character",
				name: "하루",
				cardJson: "{}",
				metaJson: "{}",
				createdAtMs: "0",
				updatedAtMs: "0",
				deletedAtMs: null,
			},
			createdItems: [
				{
					id: "regex-quiet",
					kind: "regex",
					name: "Status",
					scope: "character",
					scopeId: "person-one",
					enabled: true,
					sortOrder: 0,
					dataJson: "[]",
					rawJson: "{}",
					createdAtMs: "0",
					updatedAtMs: "0",
					deletedAtMs: null,
				},
			],
		});
		vi.spyOn(transport.commands, "regexDetectStatusPanelsV1").mockResolvedValue([candidate("regex-quiet")]);

		const imports = createImports(transport, reload);
		await imports.run(true, [new File(["{}"], "haru.json", { type: "application/json" })]);

		expect(imports.report).not.toBeNull();
		expect(imports.report?.statusCandidates).toEqual([candidate("regex-quiet")]);
	});

	it("감지 IPC가 실패해도 가져오기를 실패 처리하지 않고 정상 완료한다", async () => {
		const transport = createMockTransport();
		vi.spyOn(transport.commands, "tavernPreviewV1").mockResolvedValue([]);
		const reload = vi.fn(async () => {});
		vi.spyOn(transport.commands, "tavernImportArchiveCheckedV1").mockResolvedValue({
			kind: "user_folder",
			createdPersonIds: ["person-a", "person-b"],
			createdRegexItemIds: ["regex-broken"],
			createdStoryIds: [],
			counts: {
				characters: 2,
				personas: 0,
				images: 0,
				chats: 0,
				lorebooks: 0,
				presets: 0,
				regexSets: 1,
				quickReplies: 0,
				warnings: [],
			},
		});
		vi.spyOn(transport.commands, "regexDetectStatusPanelsV1").mockRejectedValue(new Error("boom"));

		const imports = createImports(transport, reload);
		const report = await imports.run(false, [new File(["PK"], "user.zip", { type: "application/zip" })]);

		expect(report?.failed).toEqual([]);
		expect(report?.statusCandidates).toEqual([]);
		expect(imports.report?.counts.characters).toBe(2);
		expect(toasts).toHaveLength(0);
	});
});


it("reports partial import even when a single card would normally be quiet", async () => {
	const transport = createMockTransport();
	vi.spyOn(transport.commands, "tavernPreviewV1").mockResolvedValue([]);
	const warning = "Example.json: Regex 1 was not activated.";
	vi.spyOn(transport.commands, "tavernImportV1").mockResolvedValue({
		detectedKind: "character", alternateGreetingCount: 0, warnings: [warning],
		createdPerson: { id: "example", kind: "character", name: "Example", cardJson: "{}", metaJson: "{}", createdAtMs: "0", updatedAtMs: "0", deletedAtMs: null },
		createdItems: [],
	});
	const imports = createImports(transport, async () => {});
	await imports.run(true, [new File(["{}"], "Example.json")]);
	expect(imports.report?.counts.warnings).toEqual([warning]);
	expect(imports.report?.failed).toEqual([]);
});
