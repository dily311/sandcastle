import type { UtilityPromptsV1_Serialize } from "$/lib/bindings";
import type { Script } from "./regexes";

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
	/** What is asked for when it is sent, in the words of SillyTavern. Empty is always. */
	injectionTrigger: string[];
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
export const REQUESTS = ["ghostwrite", "memoryQuery", "memoryExtract", "memoryCompress", "chapterSummary", "translate", "imagePrompt", "routine", "phoneProfile", "phoneFeed", "aside", "stageDirection"] as const satisfies PromptName[];
type Data = Record<string, unknown>;

const object = (value: unknown): Data => (value && typeof value === "object" && !Array.isArray(value) ? (value as Data) : {});
const number = (value: unknown) => (typeof value === "number" ? value : null);
const list = (value: unknown) => (Array.isArray(value) ? value.filter(one => typeof one === "string") : []);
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
			injectionTrigger: list(p.injectionTrigger ?? p.injection_trigger),
		}),
	);
	const order = (Array.isArray(data.promptOrder) ? data.promptOrder : []).map(id => text(id));
	const options = { temperature: number(data.temperature), maxTokens: number(data.maxTokens), topP: number(data.topP), topK: number(data.topK) };
	if (!order.length) return { blocks: listed, options };
	const blocks = order.map(id => listed.find(b => b.identifier === id) ?? { identifier: id, name: id, role: "system", content: "", enabled: true, marker: true, injectionPosition: 0, injectionDepth: 0, injectionTrigger: [] });
	// Blocks outside the order are not sent, so they show as off.
	return { blocks: [...blocks, ...listed.filter(b => !order.includes(b.identifier)).map(b => ({ ...b, enabled: false }))], options };
}
/** Writes the edited parts back over what the preset had. */
export function writePreset(dataJson: string, blocks: Block[], options: Options, overrides: Overrides, scripts?: Script[]): string {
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
	if (scripts) data.regexScripts = scripts;
	if (Array.isArray(data.regexScripts)) data.regexEnabled = data.regexScripts.length > 0;
	return JSON.stringify({ ...data, utilityPrompts: told.length ? Object.fromEntries(told) : undefined, ...options, prompts: blocks, promptOrder: blocks.map(b => b.identifier) });
}
/** When a block can be sent. Another try at a reply and a swipe are one thing in this app. */
export const TIMES = { send: ["normal"], continue: ["continue"], again: ["regenerate", "swipe"], ghostwrite: ["impersonate"] } as const;
export type Time = keyof typeof TIMES;
export const times = Object.keys(TIMES) as Time[];
/** Empty for a block that is always sent. */
export const timesOf = (b: Block) => times.filter(time => TIMES[time].some(word => b.injectionTrigger.includes(word)));
/** Turns one time on or off. All of them, or none, is always. Words this app does not know stay. */
export function atTimes(b: Block, time: Time): string[] {
	const now = timesOf(b);
	const next = now.includes(time) ? now.filter(one => one !== time) : [...now, time];
	if (!next.length || next.length === times.length) return [];
	const known: string[] = times.flatMap(one => [...TIMES[one]]);
	return [...times.filter(one => next.includes(one)).flatMap(one => [...TIMES[one]]), ...b.injectionTrigger.filter(word => !known.includes(word))];
}
export const freshBlock = (name: string): Block => ({ identifier: `custom-${crypto.randomUUID()}`, name, role: "system", content: "", enabled: true, marker: false, injectionPosition: 0, injectionDepth: 0, injectionTrigger: [] });
/** Where the conversation goes. What comes after it is sent after it. */
export const isHistory = (b: Block) => b.identifier === "chatHistory" || b.identifier === "chat_history";
/** What a story without a preset is told. A new preset starts from it. */
export const FIRST_WORDS = "Continue the story in character as the listed speakers.";
