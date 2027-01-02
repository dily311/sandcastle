import type {
	BindStoryLibraryInputV1_Deserialize as BindStoryLibraryInput,
	CreateStoryWithGreetingInputV1_Deserialize as CreateStoryWithGreetingInput,
	IpcErrorV1,
	LibraryItemV1_Serialize as LibraryItem,
	LibraryKindV1 as LibraryKind,
	LibraryScopeV1 as LibraryScope,
	PersonRecordV1_Serialize as PersonRecord,
	PromptPreviewV1 as PromptPreview,
	LoreReportV1,
	ProviderKindV1 as ProviderKind,
	RegexPreviewInputV1_Deserialize as RegexPreviewInput,
	RegexPreviewResultV1 as RegexPreviewResult,
	StartGenerateInputV1_Deserialize as StartGenerateInput,
	StoryLibraryBindingV1_Serialize as StoryLibraryBinding,
	TavernImportResultV1_Serialize as TavernImportResult,
	TavernImportInputV1_Deserialize,
	TavernImportConflictV1_Serialize,
	commands,
} from "$/lib/bindings";
import phase3Golden from "../../../plans/contracts/phase3-v1.fixtures.json?raw";
import { planFourBuckets, type Phase1MockContext } from "./phase1Mock";
import { lorePattern } from "../loreKeys";

export interface Phase3Fixtures {
	libraryItems: LibraryItem[];
	upsertInput: {
		id: string | null;
		kind: LibraryKind;
		name: string;
		scope: LibraryScope;
		scopeId: string | null;
		enabled: boolean;
		sortOrder: number;
		dataJson: string;
		rawJson: string | null;
	};
	deleteResult: {
		id: string;
		deletedAtMs: string;
	};
	tavernImportInput: {
		fileName: string;
		payloadBase64: string;
		scope: LibraryScope | null;
		scopeId: string | null;
	};
	tavernImportResult: TavernImportResult;
	bindInput: BindStoryLibraryInput;
	storyBinding: StoryLibraryBinding;
	createWithGreetingInput: CreateStoryWithGreetingInput;
	regexPreviewInput: RegexPreviewInput;
	regexPreviewResult: RegexPreviewResult;
	promptPreview: PromptPreview;
	errors: {
		tavernParseError: IpcErrorV1;
		libraryItemNotFound: IpcErrorV1;
		swipeNotFound: IpcErrorV1;
	};
}

export const phase3Fixtures: Phase3Fixtures = JSON.parse(phase3Golden);

type Phase3Commands = Pick<
	typeof commands,
	| "tavernPreviewV1"
	| "tavernImportV1"
	| "libraryListV1"
	| "libraryUpsertV1"
	| "libraryDeleteV1"
	| "storyBindLibraryV1"
	| "storyGetLibraryBindingV1"
	| "storyCreateWithGreetingV1"
	| "storySelectSwipeV1"
	| "libraryPreviewRegexV1"
	| "generatePreviewPromptV1"
>;

interface StoredBinding {
	presetId: string | null;
	lorebookIds: string[];
}

interface ParsedPresetPrompt {
	identifier?: string;
	name?: string;
	role?: string;
	content?: string;
	enabled?: boolean;
}

interface ParsedLoreEntry {
	uid?: string | number;
	comment?: string;
	keys?: string[];
	key?: string[];
	secondaryKeys?: string[];
	keysecondary?: string[];
	secondary_keys?: string[];
	selective?: boolean;
	selectiveLogic?: number;
	selective_logic?: number;
	content?: string;
	constant?: boolean;
	enabled?: boolean;
	disable?: boolean;
	order?: number;
}

function lorePreview(messages: string[]) {
	const folded = messages.map(s => s.toLowerCase());
	const encoder = new TextEncoder();
	const texts = messages.filter(s => encoder.encode(s).length <= 256 * 1024);
	type Hit = boolean | "budget" | "invalid" | "limit";
	const cache = new Map<string, Hit>();
	const end = performance.now() + 500;
	const matches = (key: string) => {
		if (typeof key !== "string" || !key) return false;
		const known = cache.get(key);
		if (known !== undefined) return known;
		if (key.startsWith("/") && key.lastIndexOf("/") > 0) {
			if (performance.now() >= end) return "budget" as const;
			if (encoder.encode(key).length > 2048) return "limit" as const;
		}
		const re = lorePattern(key);
		if (re === undefined) return folded.some(s => s.includes(key.toLowerCase()));
		let hit: Hit = re ? texts.some(s => re.test(s)) : "invalid";
		if (hit === false && texts.length < messages.length) hit = "limit";
		cache.set(key, hit);
		return hit;
	};
	function condition(keys: string[], logic = 0): Hit {
		const all = logic === 2 || logic === 3;
		const positive = logic !== 1 && logic !== 2;
		let result: Hit = all;
		for (const key of keys) {
			const hit = matches(key);
			if (typeof hit === "string") result = hit;
			else if ((hit === positive) !== all) return !all;
		}
		return result;
	}
	return (entry: ParsedLoreEntry) => {
		const keys = entry.keys ?? entry.key;
		const primary = Array.isArray(keys) && condition(keys);
		if (primary !== true) return primary;
		const secondary = entry.secondaryKeys ?? entry.keysecondary ?? entry.secondary_keys;
		if (!entry.selective || !Array.isArray(secondary) || !secondary.length) return true;
		return condition(secondary, entry.selectiveLogic ?? entry.selective_logic);
	};
}

interface ParsedRegexRule {
	findRegex?: string;
	replaceString?: string;
	placement?: Array<string | number>;
	disabled?: boolean;
	markdownOnly?: boolean;
	promptOnly?: boolean;
	substituteRegex?: string | number;
}

const MAX_BASE64_BYTES = 22 * 1024 * 1024;
const MAX_DECODED_BYTES = 16 * 1024 * 1024;
const PNG_SIGNATURE = [0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a];

const nowMs = () => Date.now().toString();

function normOpt(value: string | null | undefined): string | null {
	if (value === null || value === undefined) return null;
	const trimmed = value.trim();
	return trimmed.length > 0 ? trimmed : null;
}

function requireText(value: string | null | undefined, field: string): string {
	const trimmed = (value ?? "").trim();
	if (!trimmed) {
		throw { code: "VALIDATION_ERROR", message: `${field} must not be empty`, retryable: false } satisfies IpcErrorV1;
	}
	return trimmed;
}

function isRecord(value: unknown): value is Record<string, unknown> {
	return typeof value === "object" && value !== null && !Array.isArray(value);
}

function pseudoHash(seed: string): string {
	let h1 = 0x811c9dc5;
	let h2 = 0x01000193;
	for (let i = 0; i < seed.length; i++) {
		const c = seed.charCodeAt(i);
		h1 = Math.imul(h1 ^ c, 0x01000193) >>> 0;
		h2 = Math.imul(h2 ^ (c + i), 0x85ebca6b) >>> 0;
	}
	return (h1.toString(16).padStart(8, "0") + h2.toString(16).padStart(8, "0")).repeat(4);
}

function throwTavernParseError(detail?: string): never {
	const base = structuredClone(phase3Fixtures.errors.tavernParseError);
	if (detail) base.message = `${base.message}: ${detail}`;
	throw base;
}

function decodeBase64Bytes(raw: string): Uint8Array {
	const cleaned = raw.replace(/\s+/g, "");
	if (!cleaned || cleaned.length > MAX_BASE64_BYTES) {
		throwTavernParseError("payloadBase64 empty or exceeds limit");
	}
	if (!/^[A-Za-z0-9+/]*={0,2}$/.test(cleaned) || cleaned.length % 4 === 1) {
		throwTavernParseError("invalid base64 encoding");
	}
	let binary: string;
	try {
		binary = atob(cleaned);
	} catch {
		throwTavernParseError("base64 decode failed");
	}
	if (binary.length > MAX_DECODED_BYTES) {
		throwTavernParseError("decoded payload exceeds limit");
	}
	const bytes = new Uint8Array(binary.length);
	for (let i = 0; i < binary.length; i++) {
		bytes[i] = binary.charCodeAt(i);
	}
	return bytes;
}

function isPng(bytes: Uint8Array): boolean {
	if (bytes.length < PNG_SIGNATURE.length) return false;
	for (let i = 0; i < PNG_SIGNATURE.length; i++) {
		if (bytes[i] !== PNG_SIGNATURE[i]) return false;
	}
	return true;
}

function readUint32BE(bytes: Uint8Array, offset: number): number {
	return (
		((bytes[offset] << 24) |
			(bytes[offset + 1] << 16) |
			(bytes[offset + 2] << 8) |
			bytes[offset + 3]) >>> 0
	);
}

function extractJsonFromTavernBytes(bytes: Uint8Array): unknown {
	const decoder = new TextDecoder("utf-8", { fatal: false });
	let jsonText: string | null = null;

	if (isPng(bytes)) {
		let offset = 8;
		let fallbackChara: string | null = null;
		while (offset + 8 <= bytes.length) {
			const length = readUint32BE(bytes, offset);
			const type = String.fromCharCode(
				bytes[offset + 4],
				bytes[offset + 5],
				bytes[offset + 6],
				bytes[offset + 7],
			);
			const dataStart = offset + 8;
			const dataEnd = dataStart + length;
			if (dataEnd + 4 > bytes.length) break;
			if (type === "tEXt") {
				const chunk = bytes.slice(dataStart, dataEnd);
				const sep = chunk.indexOf(0);
				if (sep > 0) {
					const keyword = decoder.decode(chunk.slice(0, sep)).toLowerCase();
					const text = decoder.decode(chunk.slice(sep + 1));
					if (keyword === "ccv3") {
						jsonText = decoder.decode(decodeBase64Bytes(text));
						break;
					}
					if (keyword === "chara" && fallbackChara === null) {
						fallbackChara = text;
					}
				}
			}
			offset = dataEnd + 4;
		}
		if (jsonText === null && fallbackChara !== null) {
			jsonText = decoder.decode(decodeBase64Bytes(fallbackChara));
		}
		if (jsonText === null) {
			throwTavernParseError("PNG missing chara/ccv3 tEXt metadata");
		}
	} else {
		jsonText = decoder.decode(bytes);
	}

	try {
		return JSON.parse(jsonText);
	} catch {
		throwTavernParseError("payload is not valid JSON");
	}
}

function parseRegexPattern(raw: string): RegExp | null {
	if (!raw) return null;
	if (raw.startsWith("/")) {
		const lastSlash = raw.lastIndexOf("/");
		if (lastSlash > 0) {
			const pattern = raw.slice(1, lastSlash);
			const flags = raw.slice(lastSlash + 1);
			try {
				return new RegExp(pattern, flags);
			} catch {
				return null;
			}
		}
	}
	try {
		return new RegExp(raw, "g");
	} catch {
		return null;
	}
}

function normalizePlacement(value: string | number): string | null {
	if (typeof value === "string") return value.trim().toLowerCase();
	switch (value) {
		case 1: return "user_input";
		case 2: return "ai_output";
		case 5: return "world_info";
		case 6: return "prompt";
		default: return null;
	}
}

function applyMacros(text: string, charName: string, userName: string): string {
	return text
		.replace(/\{\{char\}\}/gi, charName)
		.replace(/\{\{user\}\}/gi, userName);
}

function minCacheTokensFor(kind: ProviderKind): number {
	switch (kind) {
		case "vertex":
		case "gemini":
		case "claude":
		case "openai":
			return 1024;
		default:
			return 0;
	}
}

function estimateMicrousd(kind: ProviderKind, model: string, inputTokens: number): string {
	if (kind === "fake" || model.includes(":free")) return "0";
	const ratePer1k = kind === "claude" ? 3000 : kind === "vertex" || kind === "gemini" ? 300 : 500;
	return String(Math.max(100, Math.round((Math.max(1, inputTokens) / 1000) * ratePer1k)));
}

export function createPhase3MockHandlers(
	requireStoryReady: () => void,
	phase1: Phase1MockContext,
): Phase3Commands {
	const items: LibraryItem[] = structuredClone(phase3Fixtures.libraryItems);
	const bindings = new Map<string, StoredBinding>([
		[
			phase3Fixtures.bindInput.storyId,
			{
				presetId: phase3Fixtures.bindInput.presetId ?? null,
				lorebookIds: [...phase3Fixtures.bindInput.lorebookIds],
			},
		],
	]);
	let serial = 0;

	const nextId = (prefix: string) => `${prefix}-${++serial}`;

	function findItem(id: string): LibraryItem | undefined {
		return items.find(i => i.id === id);
	}

	function findActiveItem(id: string, expectedKind?: LibraryKind): LibraryItem | undefined {
		const item = findItem(id);
		if (!item || item.deletedAtMs !== null) return undefined;
		if (expectedKind && item.kind !== expectedKind) return undefined;
		return item;
	}

	function resolveBinding(storyId: string): StoryLibraryBinding {
		const story = phase1.getStory(storyId);
		if (!story) {
			throw { code: "STORY_NOT_FOUND", message: `Story ${storyId} not found`, retryable: false } satisfies IpcErrorV1;
		}
		const stored = bindings.get(storyId);
		const presetId = stored?.presetId ?? null;
		const fallbackPresetUsed = presetId !== null && !findActiveItem(presetId, "preset");
		const lorebookIds = (stored?.lorebookIds ?? []).filter(id => Boolean(findActiveItem(id, "lorebook")));
		return {
			storyId,
			presetId: fallbackPresetUsed ? null : presetId,
			lorebookIds,
			fallbackPresetUsed,
			cacheEpoch: story.cacheEpoch,
		};
	}

	function createLibraryItem(
		kind: LibraryKind,
		name: string,
		scope: LibraryScope,
		scopeId: string | null,
		dataJson: string,
		rawJson: string,
		enabled = true,
		sortOrder = items.length,
	): LibraryItem {
		const ts = nowMs();
		const item: LibraryItem = {
			id: nextId(`lib-${kind}`),
			kind,
			name,
			scope,
			scopeId,
			enabled,
			sortOrder,
			dataJson,
			rawJson,
			createdAtMs: ts,
			updatedAtMs: ts,
			deletedAtMs: null,
		};
		items.push(item);
		return item;
	}

	function makeUniquePersonId(name: string): string {
		const slug = name.toLowerCase().replace(/[^a-z0-9]+/g, "-").replace(/^-|-$/g, "") || "char";
		const base = `person-${slug}-imported`;
		if (!phase1.getPerson(base)) return base;
		let n = 2;
		while (phase1.getPerson(`${base}-${n}`)) n++;
		return `${base}-${n}`;
	}

	async function importFile(input: TavernImportInputV1_Deserialize, preview: boolean): Promise<TavernImportResult & { conflicts?: TavernImportConflictV1_Serialize[] }> {
		requireStoryReady();
		const fileName = requireText(input.fileName, "fileName");
		const bytes = decodeBase64Bytes(input.payloadBase64);
		const parsed = extractJsonFromTavernBytes(bytes);
		const scope: LibraryScope = input.scope ?? "global";
		const scopeId = normOpt(input.scopeId);
		const summary = (kind: TavernImportResult["detectedKind"], conflicts: TavernImportConflictV1_Serialize[]): TavernImportResult & { conflicts: TavernImportConflictV1_Serialize[] } => ({
			detectedKind: kind, createdPerson: null, createdItems: [], alternateGreetingCount: 0, warnings: [], conflicts,
		});
		const matches = (kind: LibraryKind, name: string) =>
			items.filter(i => i.kind === kind && i.name === name && i.scope === scope && i.scopeId === scopeId && i.deletedAtMs === null);
		const check = (candidates: { id: string; name: string; updatedAtMs: string }[]) => {
			const target = input.overwrite;
			if (!target) return undefined;
			const chosen = candidates.find(c => c.id === target.id && c.name === target.name && c.updatedAtMs === target.updatedAtMs);
			if (!chosen) throw { code: "VALIDATION_ERROR", message: "Stale import target", retryable: false } satisfies IpcErrorV1;
			return chosen.id;
		};
		const toConflict = ({ id, name, updatedAtMs }: { id: string; name: string; updatedAtMs: string }) => ({ id, name, updatedAtMs });
		const libraryImport = (kind: "preset" | "regex" | "lorebook" | "quick_reply", name: string, data: string, raw: string): TavernImportResult & { conflicts?: TavernImportConflictV1_Serialize[] } => {
			const candidates = matches(kind, name);
			if (preview) return summary(kind, candidates.map(toConflict));
			const id = check(candidates);
			const existing = candidates.find(i => i.id === id);
			const item = existing ?? createLibraryItem(kind, name, scope, scopeId, data, raw);
			if (existing) Object.assign(existing, { dataJson: data, rawJson: raw, updatedAtMs: nowMs() });
			return { detectedKind: kind, createdPerson: null, createdItems: [structuredClone(item)], alternateGreetingCount: 0, warnings: [] };
		};

		// Regex script array import
		if (Array.isArray(parsed)) {
			const scripts = parsed.filter(entry => isRecord(entry) && typeof entry.findRegex === "string");
			if (!scripts.length) throwTavernParseError("array payload did not contain supported regex scripts");
			const raw = JSON.stringify(scripts);
			return libraryImport("regex", fileName, raw, raw);
		}

		if (!isRecord(parsed)) {
			throwTavernParseError("expected JSON object or regex script array");
		}

		const rawJson = JSON.stringify(parsed);

		// Character card V2/V3 (or flat V1 with name + first_mes)
		const isCharSpec =
			parsed.spec === "chara_card_v2" ||
			parsed.spec === "chara_card_v3" ||
			(isRecord(parsed.data) && typeof parsed.data.name === "string" && (typeof parsed.data.first_mes === "string" || typeof parsed.data.description === "string")) ||
			(typeof parsed.name === "string" && typeof parsed.first_mes === "string");
		if (isCharSpec) {
			const data = isRecord(parsed.data) ? parsed.data : parsed;
			const name = normOpt(typeof data.name === "string" ? data.name : null);
			if (!name) throwTavernParseError("character card missing name");
			const candidates = (await phase1.handlers.storyListPeopleV1(false)).filter(p => p.kind === "character" && p.name === name);
			if (preview) return summary("character", candidates.map(toConflict));
			const existingId = check(candidates);
			const alternateGreetings = Array.isArray(data.alternate_greetings)
				? data.alternate_greetings.filter((g): g is string => typeof g === "string")
				: [];
			const cardObj: Record<string, unknown> = {};
			for (const key of ["description", "personality", "scenario", "first_mes", "mes_example", "system_prompt"]) {
				if (typeof data[key] === "string") cardObj[key] = data[key];
			}
			if (alternateGreetings.length > 0) cardObj.alternate_greetings = alternateGreetings;

			const createdPerson: PersonRecord = existingId ? await phase1.handlers.storyUpdatePersonV1({ id: existingId, name, cardJson: JSON.stringify(cardObj) }) : phase1.addInternalPerson({
				id: makeUniquePersonId(name),
				kind: "character",
				name,
				cardJson: JSON.stringify(cardObj),
				metaJson: "{}",
			});

			const createdItems: LibraryItem[] = [];
			if (isRecord(data.character_book) && (Array.isArray(data.character_book.entries) || isRecord(data.character_book.entries))) {
				const bookRaw = data.character_book.entries;
				const bookEntries = Array.isArray(bookRaw) ? bookRaw : Object.values(bookRaw);
				const bookName = normOpt(typeof data.character_book.name === "string" ? data.character_book.name : null) ?? `${name} Lorebook`;
				createdItems.push(
					createLibraryItem(
						"lorebook",
						bookName,
						input.scope ?? "character",
						scopeId ?? createdPerson.id,
						JSON.stringify({ entries: bookEntries }),
						JSON.stringify(data.character_book),
					),
				);
			}

			return {
				detectedKind: "character",
				createdPerson,
				createdItems: structuredClone(createdItems),
				alternateGreetingCount: alternateGreetings.length, warnings: [],
			};
		}

		// Single regex script
		if (typeof parsed.findRegex === "string" || typeof parsed.scriptName === "string") {
			return libraryImport("regex", fileName, rawJson, rawJson);
		}

		// Quick Reply set
		if (Array.isArray(parsed.qrList)) {
			return libraryImport("quick_reply", fileName, rawJson, rawJson);
		}

		// Lorebook / World Info
		if (Array.isArray(parsed.entries) || isRecord(parsed.entries)) {
			const rawEntries = Array.isArray(parsed.entries) ? parsed.entries : Object.values(parsed.entries);
			return libraryImport("lorebook", fileName, JSON.stringify({ entries: rawEntries }), rawJson);
		}

		// Preset / Chat Completion
		if (Array.isArray(parsed.prompts) || Array.isArray(parsed.prompt_order) || typeof parsed.temperature === "number") {
			const extensions = isRecord(parsed.extensions) ? parsed.extensions : {};
			const scripts = parsed.regex_scripts ?? extensions.regex_scripts ?? parsed.regexScripts ?? extensions.regexScripts;
			if (!Array.isArray(scripts) || !scripts.length) return libraryImport("preset", fileName, rawJson, rawJson);
			const own = isRecord(extensions.sandcastle) ? extensions.sandcastle : {};
			const data = { ...parsed, regexScripts: scripts, regexEnabled: parsed.regexEnabled ?? own.regexEnabled ?? true };
			return libraryImport("preset", fileName, JSON.stringify(data), rawJson);
		}

		throwTavernParseError("unrecognized SillyTavern asset schema");
	}
	return {
		tavernPreviewV1: async input => (await importFile(input, true)).conflicts ?? [],
		tavernImportV1: async input => importFile(input, false),

		libraryListV1: async (kind, includeDeleted) => {
			requireStoryReady();
			return structuredClone(
				items
					.filter(item => (kind === null || item.kind === kind) && (includeDeleted || item.deletedAtMs === null))
					.sort((a, b) => a.sortOrder - b.sortOrder || a.id.localeCompare(b.id)),
			);
		},

		libraryUpsertV1: async input => {
			requireStoryReady();
			const name = requireText(input.name, "name");
			try {
				JSON.parse(input.dataJson);
			} catch {
				throw { code: "VALIDATION_ERROR", message: "dataJson must be valid JSON", retryable: false } satisfies IpcErrorV1;
			}
			const rawJson = normOpt(input.rawJson) ?? input.dataJson;
			const ts = nowMs();
			const existingId = normOpt(input.id);
			const existing = existingId ? findItem(existingId) : undefined;
			if (existing) {
				existing.kind = input.kind;
				existing.name = name;
				existing.scope = input.scope;
				existing.scopeId = normOpt(input.scopeId);
				existing.enabled = input.enabled;
				existing.sortOrder = Math.floor(input.sortOrder);
				existing.dataJson = input.dataJson;
				existing.rawJson = rawJson;
				existing.updatedAtMs = ts;
				return structuredClone(existing);
			}
			const created: LibraryItem = {
				id: existingId ?? nextId(`lib-${input.kind}`),
				kind: input.kind,
				name,
				scope: input.scope,
				scopeId: normOpt(input.scopeId),
				enabled: input.enabled,
				sortOrder: Math.floor(input.sortOrder),
				dataJson: input.dataJson,
				rawJson,
				createdAtMs: ts,
				updatedAtMs: ts,
				deletedAtMs: null,
			};
			items.push(created);
			return structuredClone(created);
		},

		libraryDeleteV1: async ids => {
			requireStoryReady();
			const gone = [...new Set(ids)].map(id => findActiveItem(requireText(id, "id")));
			if (gone.some(item => !item)) throw structuredClone(phase3Fixtures.errors.libraryItemNotFound);
			const ts = nowMs();
			for (const item of gone) Object.assign(item!, { deletedAtMs: ts, updatedAtMs: ts });
			return false;
		},

		storyBindLibraryV1: async input => {
			requireStoryReady();
			const storyId = requireText(input.storyId, "storyId");
			const story = phase1.getStory(storyId);
			if (!story) {
				throw { code: "STORY_NOT_FOUND", message: `Story ${storyId} not found`, retryable: false } satisfies IpcErrorV1;
			}
			const presetId = normOpt(input.presetId);
			if (presetId !== null && !findActiveItem(presetId, "preset")) {
				throw structuredClone(phase3Fixtures.errors.libraryItemNotFound);
			}
			const lorebookIds = [...new Set((input.lorebookIds ?? []).map(s => s.trim()).filter(Boolean))];
			for (const lid of lorebookIds) {
				if (!findActiveItem(lid, "lorebook")) {
					throw structuredClone(phase3Fixtures.errors.libraryItemNotFound);
				}
			}
			bindings.set(storyId, { presetId, lorebookIds });
			phase1.bumpStoryCacheEpoch(storyId);
			return resolveBinding(storyId);
		},

		storyGetLibraryBindingV1: async storyId => {
			requireStoryReady();
			return resolveBinding(requireText(storyId, "storyId"));
		},

		storyCreateWithGreetingV1: async input => {
			requireStoryReady();
			const characterId = requireText(input.characterId, "characterId");
			const greetingBody = requireText(input.greetingBody, "greetingBody");
			const story = phase1.addInternalStory(input.story);
			const swipes = [
				greetingBody,
				...(input.alternateGreetings ?? []).filter(g => g.trim().length > 0),
			];
			const audienceIds = [...new Set((input.audienceIds ?? []).map(s => s.trim()).filter(Boolean))];
			phase1.appendInternalEvent({
				storyId: story.id,
				uid: `greeting:${story.id}`,
				channel: "scene",
				kind: "message",
				actorId: characterId,
				body: swipes[0],
				audienceIds: audienceIds.length > 0 ? audienceIds : [characterId],
				metaJson: JSON.stringify({ swipes, activeSwipeIndex: 0 }),
			});
			return phase1.getTimelineSnapshot(story.id);
		},

		storySelectSwipeV1: async (storyId, seq, swipeIndex) => {
			requireStoryReady();
			const sid = requireText(storyId, "storyId");
			const seqStr = requireText(seq, "seq");
			const story = phase1.getStory(sid);
			if (!story) {
				throw { code: "STORY_NOT_FOUND", message: `Story ${sid} not found`, retryable: false } satisfies IpcErrorV1;
			}
			const event = phase1.getEffectiveEvent(sid, seqStr);
			if (!event) {
				throw structuredClone(phase3Fixtures.errors.swipeNotFound);
			}
			let meta: Record<string, unknown>;
			try {
				const parsedMeta: unknown = JSON.parse(event.metaJson || "{}");
				meta = isRecord(parsedMeta) ? parsedMeta : {};
			} catch {
				meta = {};
			}
			const swipes = Array.isArray(meta.swipes)
				? meta.swipes.filter((s): s is string => typeof s === "string")
				: [];
			if (!Number.isInteger(swipeIndex) || swipeIndex < 0 || swipeIndex >= swipes.length) {
				throw structuredClone(phase3Fixtures.errors.swipeNotFound);
			}
			meta.activeSwipeIndex = swipeIndex;
			return phase1.updateInternalEventSwipe(sid, seqStr, swipes[swipeIndex], JSON.stringify(meta));
		},

		libraryPreviewRegexV1: async input => {
			requireStoryReady();
			let outputText = input.sampleText;
			if (input.applyResponseLint) {
				outputText = outputText.replace(/<think>[\s\S]*?<\/think>/gi, "");
			}
			const targetPlacement = input.placement.trim().toLowerCase();
			const targetKind = input.target.trim().toLowerCase();
			const storyId = normOpt(input.storyId);
			let appliedRuleCount = 0;
			let skippedRuleCount = 0;

			if (input.scriptJson) {
				const [script] = [JSON.parse(input.scriptJson)].flat();
				const [, body, flags] = /^\/([\s\S]+)\/([a-z]*)$/.exec(script.findRegex) ?? [null, script.findRegex, "g"];
				try {
					const tried = outputText.replace(new RegExp(body, flags), script.replaceString);
					return { outputText: tried, appliedRuleCount: tried === outputText ? 0 : 1, skippedRuleCount: 0 };
				} catch {
					return { outputText, appliedRuleCount: 0, skippedRuleCount: 1 };
				}
			}
			const regexItems = items
				.filter(item => item.kind === "regex" && item.deletedAtMs === null)
				.filter(item => item.scope !== "story" || !storyId || item.scopeId === storyId)
				.sort((a, b) => a.sortOrder - b.sortOrder || a.id.localeCompare(b.id));

			for (const item of regexItems) {
				if (!item.enabled) {
					skippedRuleCount++;
					continue;
				}
				let rule: ParsedRegexRule;
				try {
					const parsed: unknown = JSON.parse(item.dataJson);
					if (!isRecord(parsed)) {
						skippedRuleCount++;
						continue;
					}
					rule = parsed as ParsedRegexRule;
				} catch {
					skippedRuleCount++;
					continue;
				}
				if (rule.disabled) {
					skippedRuleCount++;
					continue;
				}
				const placements = Array.isArray(rule.placement)
					? rule.placement.map(normalizePlacement).filter((p): p is string => p !== null)
					: [];
				if (placements.length > 0 && !placements.includes(targetPlacement)) {
					skippedRuleCount++;
					continue;
				}
				if (targetKind === "prompt" && rule.markdownOnly) {
					skippedRuleCount++;
					continue;
				}
				if (targetKind === "stored" && rule.promptOnly) {
					skippedRuleCount++;
					continue;
				}
				let findRaw = typeof rule.findRegex === "string" ? rule.findRegex : "";
				if (rule.substituteRegex && rule.substituteRegex !== "none") {
					findRaw = applyMacros(findRaw, input.characterName, input.userName);
				}
				const regex = parseRegexPattern(findRaw);
				if (!regex) {
					skippedRuleCount++;
					continue;
				}
				const replaceStr = applyMacros(
					typeof rule.replaceString === "string" ? rule.replaceString : "",
					input.characterName,
					input.userName,
				);
				outputText = outputText.replace(regex, replaceStr);
				appliedRuleCount++;
			}

			return { outputText, appliedRuleCount, skippedRuleCount };
		},

		generatePreviewPromptV1: async (input: StartGenerateInput) => {
			requireStoryReady();
			const storyId = requireText(input.storyId, "storyId");
			const profileId = requireText(input.profileId, "profileId");
			const speakerIds = [...new Set((input.speakerIds ?? []).map(s => s.trim()).filter(Boolean))];
			if (speakerIds.length === 0 && !input.narrator) {
				throw { code: "VALIDATION_ERROR", message: "speakerIds must contain at least one ID", retryable: false } satisfies IpcErrorV1;
			}
			const story = phase1.getStory(storyId);
			if (!story) {
				throw { code: "STORY_NOT_FOUND", message: `Story ${storyId} not found`, retryable: false } satisfies IpcErrorV1;
			}
			const profile = phase1.getProfile(profileId);
			if (!profile) {
				throw { code: "PROVIDER_PROFILE_NOT_FOUND", message: `Provider profile ${profileId} not found`, retryable: false } satisfies IpcErrorV1;
			}

			const binding = resolveBinding(storyId);
			const charName = phase1.getPerson(speakerIds[0])?.name ?? speakerIds[0] ?? "Narrator";
			const userName = input.userActorId ? phase1.getPerson(input.userActorId)?.name ?? "User" : "User";

			const systemParts: string[] = [];
			const activePreset = binding.presetId ? findActiveItem(binding.presetId, "preset") : undefined;
			let fallbackPresetUsed = binding.fallbackPresetUsed;
			if (activePreset && activePreset.enabled) {
				try {
					const presetData: unknown = JSON.parse(activePreset.dataJson);
					if (isRecord(presetData) && Array.isArray(presetData.prompts)) {
						for (const p of presetData.prompts as ParsedPresetPrompt[]) {
							if (p.enabled !== false && typeof p.content === "string" && p.content.trim()) {
								systemParts.push(applyMacros(p.content.trim(), charName, userName));
							}
						}
					}
				} catch {
					fallbackPresetUsed = true;
				}
			} else {
				fallbackPresetUsed = true;
			}
			if (fallbackPresetUsed || systemParts.length === 0) {
				systemParts.push(applyMacros("Write immersive roleplay as {{char}} for {{user}}.", charName, userName));
			}

			const timeline = phase1.getTimelineSnapshot(storyId);
			const messages = timeline.events.map(e => e.body);
			if (input.userMessageBody != null) messages.push(input.userMessageBody);
			const triggered = lorePreview(messages);
			const loreReport: LoreReportV1 = { skipped: 0, examples: [] };

			let triggeredConstantLoreCount = 0;
			let triggeredKeywordLoreCount = 0;
			for (const lid of binding.lorebookIds) {
				const book = findActiveItem(lid, "lorebook");
				if (!book || !book.enabled) continue;
				try {
					const bookData: unknown = JSON.parse(book.dataJson);
					if (!isRecord(bookData) || !(Array.isArray(bookData.entries) || isRecord(bookData.entries))) continue;
					for (const [id, rawEntry] of Object.entries(bookData.entries) as [string, ParsedLoreEntry][]) {
						if (rawEntry.enabled === false || rawEntry.disable === true) continue;
						const content = typeof rawEntry.content === "string" ? rawEntry.content.trim() : "";
						if (!content) continue;
						if (rawEntry.constant) {
							triggeredConstantLoreCount++;
							systemParts.push(applyMacros(content, charName, userName));
						} else {
							const hit = triggered(rawEntry);
							if (hit === true) triggeredKeywordLoreCount++;
							else if (typeof hit === "string") {
								loreReport.skipped++;
								if (loreReport.examples.length < 12) loreReport.examples.push({ book: book.name, entry: rawEntry.comment || String(rawEntry.uid ?? id), reason: hit });
							}
						}
					}
				} catch {
					// Ignore malformed lorebook JSON in preview mock.
				}
			}

			const zone1System = systemParts.join("\n");
			const resolvedModel = normOpt(input.modelOverride) ?? profile.defaultModel;
			const prefixHash = pseudoHash(
				`${storyId}:${story.cacheEpoch}:${fallbackPresetUsed}:${zone1System}:${input.groupSecretFilter}:${speakerIds.join(",")}`,
			);
			const userTokens = Math.ceil((input.userMessageBody?.length ?? 0) / 4) + 120;
			const staticTokens = Math.max(400, Math.ceil(zone1System.length / 4));
			const plan = planFourBuckets({
				maxContextTokens: profile.maxContextTokens,
				maxOutputTokens: profile.maxOutputTokens,
				staticSystemTokens: staticTokens,
				currentUserInputTokens: userTokens,
				pinnedMemoryTokens: 200,
				activeShortTermTokens: 300,
				recentKTokens: Math.max(200, timeline.events.length * 120),
			});

			const storyTime = new Date(Number(story.clock.effectiveClockAtMs) || 1766188800000).toLocaleString("sv").replace(" ", "T");
			const zone2DynamicSummary = `Story time: ${storyTime}\nTriggered keyword lore: ${triggeredKeywordLoreCount}`;

			return {
				storyId,
				providerKind: profile.providerKind,
				resolvedModel,
				cacheEpoch: story.cacheEpoch,
				prefixHash,
				zone1System,
				zone1HistoryCount: timeline.events.length,
				zone2DynamicSummary,
				triggeredConstantLoreCount,
				triggeredKeywordLoreCount,
				loreReport,
				lastLoreReport: { skipped: 0, examples: [] },
				fallbackPresetUsed,
				minCacheTokens: minCacheTokensFor(profile.providerKind),
				plan,
				estimatedMicrousd: estimateMicrousd(profile.providerKind, resolvedModel, staticTokens + userTokens),
				inputTokens: staticTokens + userTokens + timeline.events.length * 120,
				historyTokens: timeline.events.length * 120,
				historyMessages: timeline.events.length,
				maxOutputTokens: profile.maxOutputTokens,
				maxContextTokens: profile.maxContextTokens,
				scriptOmissions: [],
				scriptNotices: [],
			};
		},
	};
}
