import type { TavernArchiveCountsV1, commands } from "$/lib/bindings";

type ArchiveCommands = Pick<typeof commands, "tavernImportArchiveV1" | "tavernExportArchiveV1" | "assetsImportZipV1" | "fileStageV1">;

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
		fileStageV1: async input => input.appendTo ?? `/mock-staging/${input.fileName}`,
	};
}
