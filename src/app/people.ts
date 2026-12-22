import type { PersonRecordV1_Serialize as Person } from "$/lib/bindings";

/** The parts of a character card people write. */
export const cardFields = ["description", "personality", "scenario", "first_mes", "mes_example", "system_prompt", "post_history_instructions"] as const;
export type CardField = (typeof cardFields)[number];

const object = (value: unknown): Record<string, unknown> => (value && typeof value === "object" && !Array.isArray(value) ? (value as Record<string, unknown>) : {});
export function parse(json: string): Record<string, unknown> {
	try {
		return object(JSON.parse(json));
	} catch {
		return {};
	}
}
/** Imported cards may keep their text one level down, under `data`. */
function body(card: Record<string, unknown>) {
	return "data" in card ? object(card.data) : card;
}
const strings = (value: unknown) => (Array.isArray(value) ? value.filter((x): x is string => typeof x === "string" && x.trim() !== "") : []);

export function cardText(person: Person, field: CardField): string {
	const value = body(parse(person.cardJson))[field];
	return typeof value === "string" ? value : "";
}
export const greetingsOf = (person: Person): string[] => {
	const card = body(parse(person.cardJson));
	return [cardText(person, "first_mes"), ...strings(card.alternate_greetings)].filter(text => text.trim() !== "");
};
export const tagsOf = (person: Person) => strings(parse(person.metaJson).tags ?? body(parse(person.cardJson)).tags);

/** Changes some text and keeps everything else the card carries. */
export function withCard(person: Person, patch: Partial<Record<CardField, string>> & { alternate_greetings?: string[] }): string {
	const card = parse(person.cardJson);
	return JSON.stringify("data" in card ? { ...card, data: { ...object(card.data), ...patch } } : { ...card, ...patch });
}

export interface Assets {
	avatar: string | null;
	background: string | null;
	expressions: { label: string; blobSha256: string }[];
}
export function assetsOf(record: { metaJson: string }): Assets {
	const assets = object(parse(record.metaJson).assets);
	const sha = (value: unknown) => (typeof value === "string" && value ? value : null);
	return {
		avatar: sha(assets.avatarBlobSha256),
		background: sha(assets.backgroundBlobSha256),
		expressions: Object.entries(object(assets.expressions)).flatMap(([label, value]) => (typeof value === "string" ? [{ label, blobSha256: value }] : [])),
	};
}

/** Fills in the names cards leave open. */
export const fillNames = (text: string, character: string, user: string) =>
	text.replace(/\{\{char\}\}|<bot>/gi, () => character).replace(/\{\{user\}\}|<user>/gi, () => user);

/** Which provider and model a story writes with. Empty when it follows the app. */
export function generationOf(story: { metaJson: string }): { profileId: string | null; model: string | null } {
	const saved = object(parse(story.metaJson).generation);
	const text = (value: unknown) => (typeof value === "string" && value ? value : null);
	return { profileId: text(saved.profileId), model: text(saved.model) };
}

/** The memo is the person's own. The author's note goes to the AI. */
export function notesOf(story: { metaJson: string }): { memo: string; authorNote: { text: string; depth: number } } {
	const meta = parse(story.metaJson);
	const note = object(meta.authorNote);
	return { memo: typeof meta.memo === "string" ? meta.memo : "", authorNote: { text: typeof note.text === "string" ? note.text : "", depth: typeof note.depth === "number" ? note.depth : 4 } };
}

export const views = ["characters", "omniscient", "limited", "observer", "first_person"] as const;
/** Who tells the story. Everyone but `characters` is a narrator. */
export type View = (typeof views)[number];
export function tellingOf(story: { metaJson: string }): { view: View | null; focusId: string | null } {
	const saved = object(parse(story.metaJson).narrator);
	return { view: views.find(v => v === saved.view) ?? null, focusId: typeof saved.focusId === "string" ? saved.focusId : null };
}
/** The event that says its actor was told the story up to there. */
export const CAUGHT_UP = "caught_up";

export const isPinned = (story: { metaJson: string }) => parse(story.metaJson).pinned === true;
/** A copy is a branch that stands beside its original instead of inside it. */
export const isCopy = (story: { metaJson: string }) => parse(story.metaJson).copy === true;
