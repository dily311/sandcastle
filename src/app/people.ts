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

/** Display names only: aliases do not change the person's identity or canonical name. */
export function normalizeAliases(values: string[]): string[] {
	const seen = new Set<string>();
	return values.map(value => value.trim()).filter(value => {
		const key = value.toLocaleLowerCase();
		if (!key || seen.has(key)) return false;
		seen.add(key);
		return true;
	});
}
export const aliasesOf = (person: Person) => (person.kind === "persona" ? normalizeAliases(strings(parse(person.metaJson).aliases)) : []);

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
}
export const PLAIN: Look = { size: null, width: null, line: null, font: "sans" };
export const isPlain = (look: Look) => look.size === null && look.width === null && look.line === null && look.font === "sans";
export function lookOf(story: { metaJson: string }): Look {
	const saved = object(parse(story.metaJson).look);
	const number = (value: unknown) => (typeof value === "number" && Number.isFinite(value) ? value : null);
	return { size: number(saved.size), width: number(saved.width), line: number(saved.line), font: saved.font === "serif" ? "serif" : "sans" };
}
export interface ChapterSummary {
	text: string;
	off: boolean;
	/** Originals sent alongside a finished chapter summary. Unset follows the app default. */
	recent?: number;
}
export interface ChapterNotes {
	/** By the `seq` of the chapter's event. What came before the first chapter is "0". */
	summaries: Record<string, ChapterSummary>;
	/** Pictures at the head of chapters, by the same key. */
	banners: Record<string, string>;
	/** The name given to what came before the first chapter. */
	opening: string;
	/** Names given to entries in the contents, by their `seq`. */
	labels: Record<string, string>;
}
export function chapterNotesOf(story: { metaJson: string }): ChapterNotes {
	const saved = object(parse(story.metaJson).chapters);
	const summaries = Object.entries(object(saved.summaries)).map(([seq, value]) => {
		const { text, off, recent } = object(value);
		const kept = typeof recent === "number" && Number.isInteger(recent) && recent >= 5 && recent <= 10 ? { recent } : {};
		return [seq, { text: typeof text === "string" ? text : "", off: off === true, ...kept }] as const;
	});
	const words = (value: unknown) => Object.fromEntries(Object.entries(object(value)).filter((entry): entry is [string, string] => typeof entry[1] === "string"));
	return { summaries: Object.fromEntries(summaries), banners: words(saved.banners), opening: typeof saved.opening === "string" ? saved.opening : "", labels: words(saved.labels) };
}
/** The card someone belongs to, and their place in it. */
export const hostTieOf = (person: { metaJson: string }) => {
	const { id, order } = object(parse(person.metaJson).host);
	return typeof id === "string" && id ? { id, order: Number(order) || 0 } : null;
};
/** What the maker of a character says to people, and whether its scripts were let in. The model never reads it. */
export const introOf = (person: { metaJson: string }) => {
	const { creator_notes, introScripts } = parse(person.metaJson);
	return { text: typeof creator_notes === "string" ? creator_notes.trim() : "", scripts: introScripts === true };
};
export const hostIdOf = (story: { metaJson: string }) => {
	const { hostId } = parse(story.metaJson);
	return typeof hostId === "string" ? hostId : null;
};
/** Someone came into the scene or left it. */
export const PRESENCE = "presence";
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
/** Who was taken off the contacts of that phone. What was said with them stays. */
export const hiddenContactsOf = (story: { metaJson: string }) => strings(object(parse(story.metaJson).contacts).hidden);

export const phoneHues = ["red", "pink", "orange", "yellow", "green", "sky", "blue", "purple"] as const;
export const phoneIcons = ["color", "plain"] as const;
export const phoneBubbles = ["plain", "round"] as const;
export const phoneFills = ["fill", "outline", "tint", "text", "person"] as const;
const HEX = /^#[0-9a-f]{6}$/i;
const SHA = /^[0-9a-f]{64}$/i;
const sha = (value: unknown) => (typeof value === "string" && SHA.test(value) ? value : null);
/** How a phone looks. Only known names and plain colors are taken, because they end up in styles. */
export interface PhoneLook {
	wall: string | null;
	room: string | null;
	mode: "light" | "dark" | null;
	color: string | null;
	icons: (typeof phoneIcons)[number];
	bubbles: (typeof phoneBubbles)[number];
	fill: (typeof phoneFills)[number];
	tail: boolean;
}
export function phoneLookOf(story: { metaJson: string } | undefined): PhoneLook {
	const { wall, room, mode, color, icons, bubbles, fill, tail } = object(parse(story?.metaJson ?? "{}").phoneLook);
	return {
		wall: sha(wall),
		room: sha(room),
		mode: mode === "light" || mode === "dark" ? mode : null,
		color: typeof color === "string" && (HEX.test(color) || (phoneHues as readonly string[]).includes(color)) ? color : null,
		icons: icons === "plain" ? "plain" : "color",
		bubbles: bubbles === "round" ? "round" : "plain",
		fill: phoneFills.find(x => x === fill) ?? "fill",
		tail: tail === true,
	};
}
/** What the color of a phone becomes behind words. */
export const softOf = (color: string) => (color.startsWith("#") ? `color-mix(in srgb, ${color} 35%, var(--color-main))` : `var(--color-${color}-soft)`);

export interface PhoneProfile {
	status: string;
	note: string;
	song: { title: string; artist: string };
	cover: string | null;
	liked: boolean;
}
function profileFrom(raw: unknown): PhoneProfile {
	const { status, note, song, cover, liked } = object(raw);
	const { title, artist } = object(song);
	const text = (value: unknown) => (typeof value === "string" ? value : "");
	return { status: text(status), note: text(note), song: { title: text(title), artist: text(artist) }, cover: sha(cover), liked: liked === true };
}
/** A story keeps its own, so that what is said in one does not show in another. Without one it is that of the person. */
export function phoneProfileOf(story: { metaJson: string }, person: { id: string; metaJson: string }): PhoneProfile {
	const own = isDaily(story) ? undefined : object(parse(story.metaJson).phoneProfiles)[person.id];
	return profileFrom(own ?? parse(person.metaJson).phoneProfile);
}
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
