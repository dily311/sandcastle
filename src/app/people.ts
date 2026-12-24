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

/** What is said about someone to people. The AI does not read it. */
export const introOf = (person: Person) => String(parse(person.metaJson).creator_notes ?? "").trim();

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

/** How the text of a story looks. Null follows the app, and so does "sans". */
export interface Look {
	size: number | null;
	width: number | null;
	line: number | null;
	font: "sans" | "serif";
	/** How entries are laid out. */
	style: (typeof entryStyles)[number];
	/** An age that the page is dressed as. */
	skin: "none" | (typeof skins)[number];
	/** A face beside every line that is said. */
	faces: boolean;
	petals: boolean;
	/** Bookmarked words are painted. */
	marks: boolean;
	pictures: boolean;
}
export const entryStyles = ["novel", "bubble", "messenger"] as const;
export const skins = ["gaehwa", "joseon", "medieval", "future"] as const;
export const PLAIN: Look = { size: null, width: null, line: null, font: "sans", style: "novel", skin: "none", faces: true, petals: true, marks: true, pictures: true };
export const isPlain = (look: Look) => (Object.keys(PLAIN) as (keyof Look)[]).every(key => look[key] === PLAIN[key]);
export function lookOf(story: { metaJson: string }): Look {
	const saved = object(parse(story.metaJson).look);
	const number = (value: unknown) => (typeof value === "number" && Number.isFinite(value) ? value : null);
	return {
		size: number(saved.size),
		width: number(saved.width),
		line: number(saved.line),
		font: saved.font === "serif" ? "serif" : "sans",
		style: entryStyles.find(one => one === saved.style) ?? PLAIN.style,
		skin: skins.find(one => one === saved.skin) ?? PLAIN.skin,
		faces: saved.faces !== false,
		petals: saved.petals !== false,
		marks: saved.marks !== false,
		pictures: saved.pictures !== false,
	};
}
export interface ChapterNotes {
	/** By the `seq` of the chapter's event. What came before the first chapter is "0". */
	summaries: Record<string, { text: string; off: boolean }>;
	/** Pictures at the head of chapters, by the same key. */
	banners: Record<string, string>;
}
export function chapterNotesOf(story: { metaJson: string }): ChapterNotes {
	const saved = object(parse(story.metaJson).chapters);
	const summaries = Object.entries(object(saved.summaries)).map(([seq, value]) => {
		const { text, off } = object(value);
		return [seq, { text: typeof text === "string" ? text : "", off: off === true }] as const;
	});
	const banners = Object.entries(object(saved.banners)).filter((entry): entry is [string, string] => typeof entry[1] === "string");
	return { summaries: Object.fromEntries(summaries), banners: Object.fromEntries(banners) };
}
/** The picture at the head of the latest chapter that has one. */
export const latestBanner = (story: { metaJson: string }): string | null =>
	Object.entries(chapterNotesOf(story).banners).reduce<[bigint, string] | null>((last, [seq, sha]) => (/^\d+$/.test(seq) && (!last || BigInt(seq) > last[0]) ? [BigInt(seq), sha] : last), null)?.[1] ?? null;
export const castOrderOf = (story: { metaJson: string }) => strings(parse(story.metaJson).castOrder);
export const CHAPTER = "chapter";
/** A picture that was drawn for the entry in its `metaJson.afterSeq`. */
export const ILLUSTRATION = "illustration";
/** Kinds that keep the books of a story and are not something that happened in it. */
export const isNote = (kind: string) => kind === "variables" || kind === CAUGHT_UP || kind === CHAPTER || kind === ILLUSTRATION;

/** The folder a story was put in, by name. */
export const folderOf = (story: { metaJson: string }): string => {
	const { folder } = parse(story.metaJson);
	return typeof folder === "string" ? folder.trim() : "";
};
/** The theme a story wears in place of the app's. */
export const themeIdOf = (story: { metaJson: string }): string | null => {
	const { theme } = parse(story.metaJson);
	return typeof theme === "string" ? theme : null;
};
export const isFavorite = (person: { metaJson: string }) => parse(person.metaJson).favorite === true;
export const isPinned = (story: { metaJson: string }) => parse(story.metaJson).pinned === true;
/** A copy is a branch that stands beside its original instead of inside it. */
export const isCopy = (story: { metaJson: string }) => parse(story.metaJson).copy === true;
/** The story behind the persona's own phone. It is not listed among stories. */
export const isDaily = (story: { metaJson: string }) => parse(story.metaJson).daily === true;
export const dailyId = (personaId: string) => `daily-${personaId}`;
/** A story that began with a talk on that phone. */
export const isFromDaily = (story: { metaJson: string }) => parse(story.metaJson).fromDaily === true;
/** Letters between other people are not the reader's to see. `cast` is given for stories that began on the phone: talks with others came along, and are not part of them. */
export const isSeen = (event: { channel: string; audienceIds: string[] }, personaId: string | null, cast?: string[]) =>
	event.channel === "scene" || ((!personaId || event.audienceIds.includes(personaId)) && (!cast || event.audienceIds.every(id => id === personaId || cast.includes(id))));

/** How one room on a phone looks, and who was sent out of it. */
export interface RoomLook {
	ground?: string;
	image?: string;
	pinned?: boolean;
	left?: string[];
}
const roomsOf = (story: { metaJson: string }): Record<string, RoomLook> => {
	const { rooms } = parse(story.metaJson);
	return rooms && typeof rooms === "object" && !Array.isArray(rooms) ? (rooms as Record<string, RoomLook>) : {};
};
export const roomLook = (story: { metaJson: string }, channel: string): RoomLook => roomsOf(story)[channel] ?? {};
export const withRoom = (story: { metaJson: string }, channel: string, change: RoomLook | null) => {
	const { [channel]: now, ...rest } = roomsOf(story);
	return { rooms: change ? { ...rest, [channel]: { ...now, ...change } } : rest };
};
/** Who the person talks to in a room. Someone sent out stays in what was said before. */
export const othersIn = (story: { metaJson: string; personaId: string | null }, thread: { channel: string; participantIds: string[] }) =>
	thread.participantIds.filter(id => id !== story.personaId && !roomLook(story, thread.channel).left?.includes(id));
