import type { CardNodeV1, LibraryItemV1_Serialize, LibraryKindV1, StoryVariableV1_Serialize, TavernArchiveCountsV1, commands } from "$/lib/bindings";

// Tags are drawn by the backend. The mock shows every text as Markdown.
const markdown = (text: string): CardNodeV1[] => [{ kind: "markdown", text, props: {}, children: [] }];

type ArchiveCommands = Pick<typeof commands, "tavernImportArchiveV1" | "tavernExportArchiveV1" | "assetsImportZipV1" | "fileStageV1" | "stickerPackImportV1" | "fontImportV1" | "storyVariablesV1" | "storyVariableHistoryV1" | "storyVariablesSetV1" | "storyCardsRenderV1" | "storyCardsListV1" | "storyCardPreviewV1">;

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
	let variables: StoryVariableV1_Serialize[] = [];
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
		storyVariablesV1: async () => {
			requireStoryReady();
			return { variables: structuredClone(variables), panels: [] };
		},
		storyVariableHistoryV1: async () => [],
		storyVariablesSetV1: async (_storyId, values) => {
			requireStoryReady();
			for (const { key, valueJson } of values) {
				variables = variables.filter(v => v.key !== key);
				variables.push({ key, valueJson, defined: false, changedSeq: "1" });
			}
			return { variables: structuredClone(variables), panels: [] };
		},
		storyCardsRenderV1: async input => {
			requireStoryReady();
			return input.texts.map(markdown);
		},
		storyCardsListV1: async () => {
			requireStoryReady();
			return [];
		},
		storyCardPreviewV1: async (_dataJson, sample) => markdown(sample),
		fileStageV1: async input => input.appendTo ?? `/mock-staging/${input.fileName}`,
	};
}
