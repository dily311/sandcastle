import { stripTags } from "$/app/side/moments";
import type { CardNodeV1, LibraryItemV1_Serialize, LibraryKindV1, StoryVariableV1_Serialize, VariableStepV1_Serialize, TavernArchiveCountsV1, commands } from "$/lib/bindings";

// Tags are drawn by the backend. The mock shows every text as Markdown.
const markdown = (text: string): CardNodeV1[] => [{ kind: "markdown", text, props: {}, children: [] }];

type ArchiveCommands = Pick<typeof commands, "tavernPreviewArchiveV1" | "tavernImportArchiveCheckedV1" | "tavernImportArchiveV1" | "tavernExportArchiveV1" | "assetsImportZipV1" | "fileStageV1" | "fileOutV1" | "fileSaveWrittenV1" | "fileReadV1" | "stickerPackImportV1" | "fontImportV1" | "fontImportGoogleV1" | "storyVariablesV1" | "storyVariableHistoryV1" | "storyVariablesSetV1" | "statusPanelPreviewV1" | "regexDetectStatusPanelsV1" | "regexAnalyzeStatusPanelV1" | "regexConvertToStatusPanelV1" | "storyCardsRenderV1" | "storyRenderEntriesV1" | "storyCardsListV1" | "storyCardPreviewV1" | "htmlViewV1" | "htmlScriptViewV1" | "tokensCountV1">;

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

/** Enough of the real parser for a message with choices. */
const choices = (text: string): CardNodeV1[] =>
	text.split(/(<Choice>[^<]*<\/Choice>)/).filter(part => part.trim()).map(part => {
		const found = /^<Choice>([^<]*)<\/Choice>$/.exec(part);
		return { kind: found ? "choice" : "markdown", text: found ? found[1] : part, props: {}, children: [] };
	});

const viewed = (html: string) => URL.createObjectURL(new Blob([`<!doctype html><meta charset="utf-8"><script>addEventListener("DOMContentLoaded",()=>new ResizeObserver(()=>parent.postMessage({height:Math.ceil(document.body.getBoundingClientRect().height)},"*")).observe(document.body))</script>${html}`], { type: "text/html" }));
export function createArchiveMockHandlers(requireStoryReady: () => void, metaOf: (storyId: string) => Promise<string>): ArchiveCommands {
	let variables: StoryVariableV1_Serialize[] = [];
	const steps: VariableStepV1_Serialize[] = [];
	let nextOrdinal = 0;
	return {
		tavernPreviewArchiveV1: async () => ({ fingerprint: "mock-archive", folders: {}, collisions: [] }),
		tavernImportArchiveCheckedV1: async input => {
			requireStoryReady();
			return { kind: input.sourcePath.endsWith(".charx") ? "charx" : "user_folder", createdPersonIds: ["mock-imported-person"], createdRegexItemIds: [], createdStoryIds: [], counts: counts(1) };
		},
		tavernImportArchiveV1: async sourcePath => {
			requireStoryReady();
			return {
				kind: sourcePath.endsWith(".charx") ? "charx" : "user_folder",
				createdPersonIds: ["mock-imported-person"],
				createdRegexItemIds: [],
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
		fontImportGoogleV1: async url => {
			requireStoryReady();
			const match = /[?&]family=([^:&]+)|\/specimen\/([^/?#]+)/i.exec(url);
			const family = match ? decodeURIComponent((match[1] || match[2]).replace(/\+/g, " ")) : "Google Font";
			return [item("font", family, { faces: [] })];
		},
		storyVariablesV1: async storyId => {
			requireStoryReady();
			const { game } = JSON.parse(await metaOf(storyId)) as { game?: { variables?: { key: string; initial: string; visibility?: string }[] } };
			const defined = (game?.variables ?? []).filter(v => !variables.some(x => x.key === v.key)).map(v => ({ key: v.key, valueJson: JSON.stringify(v.initial), defined: true, changedSeq: null, tainted: false, varScope: "story_public", knownToPlayer: (v.visibility ?? "system") !== "system" }));
			return { variables: [...structuredClone(variables), ...defined], panels: [] };
		},
		storyVariableHistoryV1: async () => structuredClone(steps),
		storyVariablesSetV1: async (_storyId, values) => {
			requireStoryReady();
			for (const { key, valueJson } of values) {
				steps.push({ seq: "1", ordinal: nextOrdinal++, source: "manual", actorName: null, excerpt: null, atMs: String(Date.now()), key, fromJson: variables.find(v => v.key === key)?.valueJson ?? null, toJson: valueJson });
				variables = variables.filter(v => v.key !== key);
				variables.push({ key, valueJson, defined: false, changedSeq: "1", tainted: false, varScope: "story_public", knownToPlayer: true });
			}
			return { variables: structuredClone(variables), panels: [] };
		},
		statusPanelPreviewV1: async (dataJson, characterName, userName) => {
			requireStoryReady();
			let template = "";
			const defs = new Map<string, string>();
			try {
				const parsed = JSON.parse(dataJson) as { template?: unknown; variables?: { key?: unknown; default?: unknown }[] };
				if (typeof parsed.template === "string") template = parsed.template;
				if (Array.isArray(parsed.variables)) {
					for (const variable of parsed.variables) {
						if (typeof variable?.key === "string" && variable.default !== undefined && variable.default !== null) {
							defs.set(variable.key.trim(), String(variable.default));
						}
					}
				}
			} catch {
				// Invalid JSON previews as empty HTML.
			}
			const esc = (text: string) => text.replace(/&/g, "&amp;").replace(/</g, "&lt;").replace(/>/g, "&gt;").replace(/"/g, "&quot;");
			const html = template
				.replace(/\{\{getvar::([^}]+)\}\}/g, (_, key: string) => esc(defs.get(key.trim()) ?? ""))
				.replaceAll("{{char}}", esc(characterName))
				.replaceAll("{{user}}", esc(userName));
			return { html, diagnostics: [], truncated: false };
		},
		regexDetectStatusPanelsV1: async () => {
			requireStoryReady();
			return [];
		},
		regexAnalyzeStatusPanelV1: async (itemId, scriptIndex, sampleText) => {
			requireStoryReady();
			return {
				itemId,
				scriptIndex,
				sourceHash: "mock-source-hash",
				name: "Mock Status Panel",
				markdownOnly: true,
				promptOnly: false,
				eligibility: "automatic",
				warnings: [],
				panelJson: JSON.stringify({ variables: [], template: "", bridges: [] }),
				sample: sampleText ? { cleanBody: sampleText, effects: [], removedSpans: [] } : null,
			};
		},
		regexConvertToStatusPanelV1: async input => {
			requireStoryReady();
			return {
				panelItemId: "mock-status_panel",
				sourceItemId: input.sourceItemId,
				scriptIndex: input.scriptIndex,
				conversionId: input.conversionId,
			};
		},
		storyCardsRenderV1: async input => {
			requireStoryReady();
			return input.texts.map(markdown);
		},
		storyRenderEntriesV1: async input => {
			requireStoryReady();
			return input.entries.map(e => choices(stripTags(e.text)));
		},
		tokensCountV1: async (_kind, _model, texts) => texts.map(text => Math.ceil(text.length / 2)),
		storyCardsListV1: async () => {
			requireStoryReady();
			return [];
		},
		htmlViewV1: async html => viewed(html),
		htmlScriptViewV1: async html => viewed(html),
		storyCardPreviewV1: async (_dataJson, sample) => markdown(sample),
		fileOutV1: async name => `/mock-staging/${name}`,
		fileSaveWrittenV1: async () => false,
		fileReadV1: async (_path, offset) => ({ dataBase64: "aGk=", nextOffset: offset === "0" ? "2" : null }),
		fileStageV1: async input => input.appendTo ?? `/mock-staging/${input.fileName}`,
	};
}
