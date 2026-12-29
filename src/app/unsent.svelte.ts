import { SvelteMap } from "svelte/reactivity";
import { namespacedKey } from "$/lib/storageNamespace";

/** What was typed and not sent yet. */
export interface Draft {
	text: string;
	pictures: string[];
	/** Written by a model, a script, or a translation. It goes out as words, never as a command. */
	literalDraft: boolean;
	/** Holds what only the people of one room may know. */
	privateDraft: boolean;
	/** The room it may go to without asking. */
	privateSourceChannel: string | null;
}
/** Where a draft belongs: one room of one story, as one persona saw it, in one restore of the data. */
export interface DraftPlace {
	storyId: string;
	channel: string;
	personaId: string | null;
	/** Who else is in the room. Empty for the scene. */
	audience: string[];
	restoreGeneration: string | null;
}
const KEY = "sandcastle.unsent";
export const EMPTY: Draft = { text: "", pictures: [], literalDraft: false, privateDraft: false, privateSourceChannel: null };

export const draftKey = ({ storyId, channel, personaId, audience, restoreGeneration }: DraftPlace) => JSON.stringify([storyId, channel, personaId ?? "", [...new Set(audience)].sort().join(","), restoreGeneration ?? ""]);
function placeOf(key: string): DraftPlace | null {
	try {
		const [storyId, channel, personaId, audience, restoreGeneration] = JSON.parse(key) as string[];
		return typeof storyId === "string" && typeof channel === "string" ? { storyId, channel, personaId: personaId || null, audience: audience ? audience.split(",") : [], restoreGeneration: restoreGeneration || null } : null;
	} catch {
		return null;
	}
}
function draftOf(saved: Partial<Draft>): Draft {
	return {
		text: String(saved.text ?? ""),
		pictures: Array.isArray(saved.pictures) ? saved.pictures.map(String) : [],
		literalDraft: saved.literalDraft === true,
		privateDraft: saved.privateDraft === true,
		privateSourceChannel: typeof saved.privateSourceChannel === "string" ? saved.privateSourceChannel : null,
	};
}

/** What was typed and not sent yet, by room. Leaving the page or the app keeps it. */
export function createUnsent() {
	const storageKey = namespacedKey(KEY);
	const drafts = new SvelteMap<string, Draft>();
	try {
		for (const [key, saved] of Object.entries(JSON.parse(localStorage.getItem(storageKey) ?? "{}")) as [string, Partial<Draft>][]) if (placeOf(key)) drafts.set(key, draftOf(saved));
	} catch {
		localStorage.removeItem(storageKey);
	}
	const keep = () => localStorage.setItem(storageKey, JSON.stringify(Object.fromEntries(drafts)));
	function put(key: string, next: Draft) {
		if (next.text || next.pictures.length) drafts.set(key, next);
		else drafts.delete(key);
		keep();
	}
	const draft = (key: string) => drafts.get(key) ?? EMPTY;
	return {
		get: (key: string) => draft(key).text,
		draft,
		/** Typed by the person. What they type is theirs, so it is no longer only words; what it holds stays private. */
		set: (key: string, text: string) => put(key, text ? { ...draft(key), text, literalDraft: false } : { ...EMPTY, pictures: draft(key).pictures }),
		/** Put there by something else than the person's own typing. */
		write: (key: string, text: string, flags: Partial<Omit<Draft, "text" | "pictures">> = {}) => put(key, { ...draft(key), text, ...flags }),
		/** The whole draft, as it was. */
		restore: (key: string, saved: Draft) => put(key, saved),
		pictures: (key: string) => draft(key).pictures,
		attach: (key: string, pictures: string[]) => put(key, { ...draft(key), pictures }),
		/** The person said a private draft may go to a wider room. It is still only words. */
		release: (key: string) => put(key, { ...draft(key), privateDraft: false, privateSourceChannel: null, literalDraft: true }),
		/** Forgets what was typed in a room that was emptied, whoever typed it. */
		forget(storyId: string, channel: string) {
			for (const key of [...drafts.keys()]) {
				const place = placeOf(key);
				if (place?.storyId === storyId && place.channel === channel) drafts.delete(key);
			}
			keep();
		},
		/** Forgets what belongs to stories that are gone, and what was typed before the data was restored. */
		prune(stories: string[], restoreGeneration: string | null) {
			const gone = [...drafts.keys()].filter(key => {
				const place = placeOf(key);
				return !place || !stories.includes(place.storyId) || (restoreGeneration !== null && place.restoreGeneration !== restoreGeneration);
			});
			for (const key of gone) drafts.delete(key);
			if (gone.length) keep();
			return gone;
		},
	};
}
export type Unsent = ReturnType<typeof createUnsent>;
