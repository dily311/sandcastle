import type { UtilityPromptsV1_Serialize } from "$/lib/bindings";

export interface Block {
	identifier: string;
	name: string;
	role: string;
	content: string;
	enabled: boolean;
	/** The app fills this in, or it marks where the story so far goes. */
	marker: boolean;
	/** 0 in order, 1 inside the conversation. */
	injectionPosition: number;
	injectionDepth: number;
}
export interface Options {
	temperature: number | null;
	maxTokens: number | null;
	topP: number | null;
	topK: number | null;
}
export type PromptName = keyof UtilityPromptsV1_Serialize;
/** What a preset says instead of the app. Absent parts follow the app. */
export interface Override {
	text?: string;
	on?: boolean;
}
export type Overrides = Partial<Record<PromptName, Override>>;
/** Instructions that go into a reply can be left out. */
export const INTO_REPLY = ["variables", "cards", "stickers", "call", "transfer", "proactiveDm", "handoffRecap", "author", "speakers", "narratorOmniscient", "narratorLimited", "narratorObserver", "narratorFirstPerson", "continueReply", "regenerateReply", "recall", "notes", "bgm", "gameScene"] as const satisfies PromptName[];
/** These are the whole request, so they can only be worded differently. */
export const REQUESTS = ["ghostwrite", "memoryQuery", "memoryExtract", "memoryCompress", "chapterSummary", "translate", "imagePrompt", "routine", "phoneProfile", "aside", "stageDirection"] as const satisfies PromptName[];
type Data = Record<string, unknown>;

const object = (value: unknown): Data => (value && typeof value === "object" && !Array.isArray(value) ? (value as Data) : {});
const number = (value: unknown) => (typeof value === "number" ? value : null);
const text = (value: unknown, otherwise = "") => (typeof value === "string" ? value : otherwise);

export function readOverrides(dataJson: string): Overrides {
	try {
		return object(object(JSON.parse(dataJson)).utilityPrompts) as Overrides;
	} catch {
		return {};
	}
}
export function readPreset(dataJson: string): { blocks: Block[]; options: Options } {
	let data: Data = {};
	try {
		data = object(JSON.parse(dataJson));
	} catch {
		// An unreadable preset shows as an empty one.
	}
	const listed = (Array.isArray(data.prompts) ? data.prompts : []).map(object).map(
		(p): Block => ({
			identifier: text(p.identifier),
			name: text(p.name) || text(p.identifier),
			role: text(p.role) || "system",
			content: text(p.content),
			enabled: p.enabled !== false,
			marker: p.marker === true,
			injectionPosition: number(p.injectionPosition ?? p.injection_position) ?? 0,
			injectionDepth: number(p.injectionDepth ?? p.injection_depth) ?? 0,
		}),
	);
	const order = (Array.isArray(data.promptOrder) ? data.promptOrder : []).map(id => text(id));
	const options = { temperature: number(data.temperature), maxTokens: number(data.maxTokens), topP: number(data.topP), topK: number(data.topK) };
	if (!order.length) return { blocks: listed, options };
	const blocks = order.map(id => listed.find(b => b.identifier === id) ?? { identifier: id, name: id, role: "system", content: "", enabled: true, marker: true, injectionPosition: 0, injectionDepth: 0 });
	// Blocks outside the order are not sent, so they show as off.
	return { blocks: [...blocks, ...listed.filter(b => !order.includes(b.identifier)).map(b => ({ ...b, enabled: false }))], options };
}
/** Writes the edited parts back over what the preset had. */
export function writePreset(dataJson: string, blocks: Block[], options: Options, overrides: Overrides): string {
	let data: Data = {};
	try {
		data = object(JSON.parse(dataJson));
	} catch {
		// Starts over.
	}
	const told = Object.entries(overrides).flatMap(([name, { text, on }]) => {
		const kept: Override = { ...(text?.trim() ? { text } : {}), ...(on === false ? { on } : {}) };
		return Object.keys(kept).length ? [[name, kept] as const] : [];
	});
	return JSON.stringify({ ...data, utilityPrompts: told.length ? Object.fromEntries(told) : undefined, ...options, prompts: blocks, promptOrder: blocks.map(b => b.identifier) });
}
export const freshBlock = (name: string): Block => ({ identifier: `custom-${crypto.randomUUID()}`, name, role: "system", content: "", enabled: true, marker: false, injectionPosition: 0, injectionDepth: 0 });
/** Where the conversation goes. What comes after it is sent after it. */
export const isHistory = (b: Block) => b.identifier === "chatHistory" || b.identifier === "chat_history";
/** What a story without a preset is told. A new preset starts from it. */
export const FIRST_WORDS = "Continue the story in character as the listed speakers.";
