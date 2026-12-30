import { SvelteMap } from "svelte/reactivity";
import { namespacedKey } from "$/lib/storageNamespace";

export type View = "story" | "game";
export const templates = ["vn", "live", "rpg"] as const;
export type Template = (typeof templates)[number];
/** Where someone reads. Named as the engine names it, so that music follows the same place. */
export interface ReadingPosition {
	eventUid: string;
	seq: string;
	activeSwipe: number;
	textHash: string;
	textOffset: number;
}
interface Saved {
	version: 1;
	view: Record<string, View>;
	template: Record<string, Template>;
	resume: Record<string, ReadingPosition>;
	/** Sound costs money, so a line speaks by itself only where this was allowed. */
	autoVoice: boolean;
	/** How often things were done here, to tell later whether walking around is worth building. Never leaves this device. */
	tallies: Record<string, number>;
}
const KEY = "sandcastle.game";
const MOST = 200;
const record = (value: unknown): Record<string, unknown> => (value && typeof value === "object" && !Array.isArray(value) ? (value as Record<string, unknown>) : {});
const isPosition = (value: unknown): value is ReadingPosition => {
	const { eventUid, seq, activeSwipe, textHash, textOffset } = record(value);
	return typeof eventUid === "string" && typeof seq === "string" && /^\d+$/.test(seq) && Number.isInteger(activeSwipe) && typeof textHash === "string" && Number.isInteger(textOffset) && (textOffset as number) >= 0;
};
const picked = <T>(value: unknown, fits: (one: unknown) => one is T) => new SvelteMap(Object.entries(record(value)).filter((entry): entry is [string, T] => fits(entry[1])));

/** A branch is a story of its own, so its id tells both. */
export const resumeKey = (storyId: string, personaId: string | null) => JSON.stringify([storyId, personaId ?? ""]);

/** What this device remembers about games: which view a story was in, and where it was read. Never part of the story. */
export function createGameLocal() {
	const storageKey = namespacedKey(KEY);
	let saved: Record<string, unknown> = {};
	try {
		saved = record(JSON.parse(localStorage.getItem(storageKey) ?? "{}"));
	} catch {
		localStorage.removeItem(storageKey);
	}
	if (saved.version !== 1) saved = {};
	const view = picked(saved.view, (v): v is View => v === "story" || v === "game");
	const template = picked(saved.template, (v): v is Template => templates.some(x => x === v));
	const resume = picked(saved.resume, isPosition);
	let autoVoice = $state(saved.autoVoice === true);
	const tallies = picked(saved.tallies, (v): v is number => Number.isInteger(v));
	const latest = <T>(map: SvelteMap<string, T>) => Object.fromEntries([...map].slice(-MOST));
	function keep() {
		const next: Saved = { version: 1, view: latest(view), template: latest(template), resume: latest(resume), autoVoice, tallies: Object.fromEntries(tallies) };
		localStorage.setItem(storageKey, JSON.stringify(next));
	}
	function put<T>(map: SvelteMap<string, T>, key: string, value: T) {
		map.delete(key);
		map.set(key, value);
		keep();
	}
	return {
		get autoVoice() {
			return autoVoice;
		},
		set autoVoice(on: boolean) {
			autoVoice = on;
			keep();
		},
		tally: (name: string) => put(tallies, name, (tallies.get(name) ?? 0) + 1),
		viewOf: (storyId: string): View => view.get(storyId) ?? "story",
		show: (storyId: string, next: View) => put(view, storyId, next),
		templateOf: (storyId: string): Template => template.get(storyId) ?? "vn",
		pick: (storyId: string, next: Template) => put(template, storyId, next),
		positionOf: (storyId: string, personaId: string | null) => resume.get(resumeKey(storyId, personaId)) ?? null,
		keepPosition: (storyId: string, personaId: string | null, at: ReadingPosition) => put(resume, resumeKey(storyId, personaId), at),
	};
}
export type GameLocal = ReturnType<typeof createGameLocal>;
