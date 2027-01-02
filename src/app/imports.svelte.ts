import type { DetectedRegexStatusPanelV1, TavernArchiveCountsV1 as Counts, TavernImportInputV1_Deserialize, TavernImportConflictV1, TavernArchiveDecisionV1_Deserialize } from "$/lib/bindings";
import { t } from "$/i18n/index.svelte";
import type { TaskTransport } from "$/lib/ipc/transport";
import { showError } from "$/ui/notices.svelte";
import { base64, pick, stage } from "./files";

export type Kind = Exclude<keyof Counts, "warnings">;
export const kinds = ["characters", "personas", "chats", "lorebooks", "presets", "regexSets", "quickReplies", "images"] as const satisfies readonly Kind[];
export interface Report {
	counts: Counts;
	people: string[];
	stories: string[];
	failed: string[];
	regexItemIds: string[];
	statusCandidates: DetectedRegexStatusPanelV1[];
}
/** Whose talk a log is. The log itself only knows names. */
export interface Asked {
	file: string;
	user: string;
	character: string;
	duplicateCount: number;
	replacement?: TavernImportConflictV1;
	answer: (who: { personaId: string | null; characterId: string | null } | null) => void;
}
export interface ArchiveChoice {
	file: string;
	folders: Record<string, number>;
	answer: (choice: "merge" | "new" | null) => void;
}
export interface Conflict {
	file: string;
	matches: TavernImportConflictV1[];
	kind?: string;
	answer: (choice: TavernImportConflictV1 | "new" | null) => void;
}
export const ACCEPT = ".zip,.charx,.png,.json,.jsonl";
const HEAD = 64 * 1024;
const ofItem: Partial<Record<string, Kind>> = { lorebook: "lorebooks", preset: "presets", regex: "regexSets", quick_reply: "quickReplies" };

/** Files of SillyTavern and RisuAI: whole user folders, cards, chat logs, and what a library holds. */
export function createImports({ commands, events }: TaskTransport, reload: () => Promise<unknown>) {
	let now = $state.raw<{ file: string; done: number; total: number } | null>(null);
	let report = $state.raw<Report | null>(null);
	let asked = $state.raw<Asked | null>(null);
	let conflict = $state.raw<Conflict | null>(null);
	let scan = $state.raw<ArchiveChoice | null>(null);

	async function checked(input: TavernImportInputV1_Deserialize) {
		const matches = await commands.tavernPreviewV1(input);
		if (!matches.length) return commands.tavernImportV1(input);
		const choice = await new Promise<Parameters<Conflict["answer"]>[0]>(answer => (conflict = { file: input.fileName, matches, answer }));
		conflict = null;
		if (!choice) return null;
		return commands.tavernImportV1(choice === "new" ? input : { ...input, overwrite: choice });
	}

	async function archive(file: File, into: Report) {
		const path = await stage(commands, file, sent => (now = { file: file.name, done: sent, total: file.size }));
		now = { file: file.name, done: 0, total: 0 };
		const stop = await events.archiveProgressV1?.listen(({ payload }) => payload.path === path && now && (now = { ...now, done: payload.done, total: payload.total }));
		try {
			const preview = await commands.tavernPreviewArchiveV1(path);
			const decisions: TavernArchiveDecisionV1_Deserialize[] = [];
			let mode: "merge" | "new" | null = "merge";
			if (preview.folders && Object.keys(preview.folders).length) {
				mode = await new Promise<"merge" | "new" | null>(answer => (scan = { file: file.name, folders: preview.folders, answer }));
				scan = null;
				if (!mode) return;
			}
			for (const row of preview.collisions) {
				if (mode === "new") {
					decisions.push({ key: row.key, action: "add_new", target: null });
					continue;
				}
				const choice = await new Promise<Parameters<Conflict["answer"]>[0]>(answer => (conflict = { file: `${file.name} · ${row.name} (${row.key})`, matches: row.matches, kind: row.kind, answer }));
				conflict = null;
				decisions.push({
					key: row.key,
					action: !choice ? "skip" : choice === "new" ? "add_new" : row.kind === "persona_fallback" ? "reuse" : "overwrite",
					target: choice && choice !== "new" ? choice : null,
				});
			}
			const { counts, createdPersonIds, createdRegexItemIds, createdStoryIds } = await commands.tavernImportArchiveCheckedV1({ sourcePath: path, fingerprint: preview.fingerprint, decisions });
			for (const kind of kinds) into.counts[kind] += counts[kind];
			into.counts.warnings.push(...counts.warnings);
			into.people.push(...createdPersonIds);
			into.stories.push(...createdStoryIds);
			into.regexItemIds.push(...createdRegexItemIds);
		} finally {
			stop?.();
		}
	}
	async function log(file: File, into: Report) {
		let names: { user_name?: unknown; character_name?: unknown } = {};
		try {
			names = JSON.parse((await file.slice(0, HEAD).text()).split("\n", 1)[0]);
		} catch {
			// The engine says what is wrong with it.
		}
		const title = file.name.replace(/\.jsonl$/i, "");
		const payloadBase64 = await base64(file);
		// Native preview binds the exact bytes and active targets; an older host cannot silently replace.
		const preview = await commands.tavernPreviewChatJsonlV1({ payloadBase64, title });
		const duplicateCount = preview.matches.length;
		let replacement: TavernImportConflictV1 | undefined;
		if (duplicateCount) {
			const choice = await new Promise<Parameters<Conflict["answer"]>[0]>(answer => (conflict = { file: file.name, matches: preview.matches, kind: "chat", answer }));
			conflict = null;
			if (!choice) return;
			if (choice !== "new") replacement = choice;
		}
		const who = await new Promise<Parameters<Asked["answer"]>[0]>(answer => (asked = { file: file.name, user: String(names.user_name ?? ""), character: String(names.character_name ?? ""), duplicateCount, replacement, answer }));
		asked = null;
		if (!who) return;
		const input = { payloadBase64, title, ...who };
		const { storyId, warnings } = replacement
			? await commands.tavernReplaceChatJsonlV1({ input, fingerprint: preview.fingerprint, target: replacement })
			: await commands.tavernImportChatJsonlV1(input);
		into.counts.warnings.push(...(warnings ?? []));
		into.counts.chats += 1;
		into.stories.push(storyId);
	}
	async function one(file: File, into: Report) {
		const result = await checked({ fileName: file.name, payloadBase64: await base64(file) });
		if (!result) return;
		const { createdPerson, createdItems } = result;
		into.counts.warnings.push(...(result.warnings ?? []));
		if (createdPerson) {
			into.counts.characters += 1;
			into.people.push(createdPerson.id);
		}
		for (const { id, kind } of createdItems) {
			const counted = ofItem[kind];
			if (counted) into.counts[counted] += 1;
			if (kind === "regex") into.regexItemIds.push(id);
		}
	}
	return {
		/** The file that is read right now, and how much of it is done. A total of 0 is not known yet. */
		get now() {
			return now;
		},
		get report() {
			return report;
		},
		get asked() {
			return asked;
		},
		get scan() { return scan; },
		get conflict() {
			return conflict;
		},
		/** The scoped library import uses the same preflight and explicit conflict decision. */
		async single(input: TavernImportInputV1_Deserialize) {
			if (now || asked || conflict) return null;
			now = { file: input.fileName, done: 0, total: 0 };
			try {
				const result = await checked(input);
				if (result?.warnings?.length) {
					const counts: Counts = { characters: 0, personas: 0, images: 0, chats: 0, lorebooks: 0, presets: 0, regexSets: 0, quickReplies: 0, warnings: result.warnings };
					for (const item of result.createdItems) {
						const kind = ofItem[item.kind];
						if (kind) counts[kind] += 1;
					}
					report = { counts, people: [], stories: [], failed: [], regexItemIds: [], statusCandidates: [] };
				}
				return result;
			} finally {
				now = null;
			}
		},
		close: () => void (report = null),
		/** `quiet` says nothing where a single card is all there was, because its page opens then. */
		async run(quiet = false, given?: File[]): Promise<Report | null> {
			if (now || asked) return null;
			const files = given ?? (await pick(ACCEPT, true));
			if (!files.length) return null;
			const into: Report = { counts: { characters: 0, personas: 0, images: 0, chats: 0, lorebooks: 0, presets: 0, regexSets: 0, quickReplies: 0, warnings: [] }, people: [], stories: [], failed: [], regexItemIds: [], statusCandidates: [] };
			for (const file of files) {
				now = { file: file.name, done: 0, total: 0 };
				try {
					await (/\.(charx|zip)$/i.test(file.name) ? archive(file, into) : /\.jsonl$/i.test(file.name) ? log(file, into) : one(file, into));
				} catch (error) {
					into.failed.push(file.name);
					showError(t("error.import", { file: file.name }), error);
				}
			}
			now = null;
			into.regexItemIds = [...new Set(into.regexItemIds)];
			if (into.regexItemIds.length) {
				try {
					into.statusCandidates = await commands.regexDetectStatusPanelsV1(into.regexItemIds);
				} catch {
					// Detection failure must never mark the import as failed.
				}
			}
			await reload();
			const { counts, people, stories, failed, statusCandidates } = into;
			const some = kinds.some(kind => counts[kind]);
			if ((some || counts.warnings.length || statusCandidates.length) && !(quiet && people.length === 1 && !stories.length && !failed.length && !counts.warnings.length && !statusCandidates.length)) report = into;
			return into;
		},
	};
}
