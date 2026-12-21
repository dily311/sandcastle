import type { LibraryItemV1_Serialize, LibraryKindV1, TavernArchiveCountsV1, commands } from "$/lib/bindings";

type ArchiveCommands = Pick<typeof commands, "tavernImportArchiveV1" | "tavernExportArchiveV1" | "assetsImportZipV1" | "fileStageV1" | "stickerPackImportV1" | "fontImportV1">;

const counts = (characters: number): TavernArchiveCountsV1 => ({
	characters,
	personas: 0,
	images: 0,
	chats: 0,
	lorebooks: 0,
	presets: 0,
	regexSets: 0,
	quickReplies: 0,
	warnings: [],
});

const item = (kind: LibraryKindV1, name: string, data: unknown): LibraryItemV1_Serialize => ({
	id: `mock-${kind}`,
	kind,
	name,
	scope: "global",
	scopeId: null,
	enabled: true,
	sortOrder: 0,
	dataJson: JSON.stringify(data),
	rawJson: "{}",
	createdAtMs: "0",
	updatedAtMs: "0",
	deletedAtMs: null,
});

export function createArchiveMockHandlers(requireStoryReady: () => void): ArchiveCommands {
	return {
		tavernImportArchiveV1: async sourcePath => {
			requireStoryReady();
			return {
				kind: sourcePath.endsWith(".charx") ? "charx" : "user_folder",
				createdPersonIds: ["mock-imported-person"],
				createdStoryIds: [],
				counts: counts(1),
			};
		},
		tavernExportArchiveV1: async () => {
			requireStoryReady();
			return counts(1);
		},
		assetsImportZipV1: async () => {
			requireStoryReady();
			return { labels: ["smile"], skipped: [] };
		},
		stickerPackImportV1: async input => {
			requireStoryReady();
			return { pack: item("sticker_pack", input.name, { stickers: [] }), skipped: [] };
		},
		fontImportV1: async () => {
			requireStoryReady();
			return [item("font", "Mock Sans", { faces: [] })];
		},
		fileStageV1: async input => input.appendTo ?? `/mock-staging/${input.fileName}`,
	};
}
