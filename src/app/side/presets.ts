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
type Data = Record<string, unknown>;

const object = (value: unknown): Data => (value && typeof value === "object" && !Array.isArray(value) ? (value as Data) : {});
const number = (value: unknown) => (typeof value === "number" ? value : null);
const text = (value: unknown, otherwise = "") => (typeof value === "string" ? value : otherwise);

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
export function writePreset(dataJson: string, blocks: Block[], options: Options): string {
	let data: Data = {};
	try {
		data = object(JSON.parse(dataJson));
	} catch {
		// Starts over.
	}
	return JSON.stringify({ ...data, ...options, prompts: blocks, promptOrder: blocks.map(b => b.identifier) });
}
export const freshBlock = (name: string): Block => ({ identifier: `custom-${crypto.randomUUID()}`, name, role: "system", content: "", enabled: true, marker: false, injectionPosition: 0, injectionDepth: 0 });
/** Where the conversation goes. What comes after it is sent after it. */
export const isHistory = (b: Block) => b.identifier === "chatHistory" || b.identifier === "chat_history";
/** What a story without a preset is told. A new preset starts from it. */
export const FIRST_WORDS = "Continue the story in character as the listed speakers.";
