import { SvelteMap } from "svelte/reactivity";
import { namespacedKey } from "$/lib/storageNamespace";

const KEY = "sandcastle.places";
const MOST = 200;

function read(): Record<string, string> {
	try {
		return JSON.parse(localStorage.getItem(namespacedKey(KEY)) ?? "{}");
	} catch {
		return {};
	}
}
/** Goes up when a story is left somewhere else. */
const moved = new SvelteMap<string, number>();
/** Latest visible live scene non-bookkeeping reading position reported by StoryView. */
const livePositions = new SvelteMap<string, { seq: string; summary: string }>();
/** The same as `placeOf`, for what is shown while the story is read. */
export const readingAt = (story: string): string | null => (moved.get(story), placeOf(story));
/** Live visible scene reading position reported synchronously by StoryView. */
export const liveReadingOf = (story: string): { seq: string; summary: string } | null => livePositions.get(story) ?? null;
export function reportLiveReading(story: string, seq: string | null, summary = "") {
	if (!seq) livePositions.delete(story);
	else livePositions.set(story, { seq, summary });
}
/** Which entry each story was left at. A story left at its end has none. */
export const placeOf = (story: string): string | null => read()[story] ?? null;
export function keepPlace(story: string, seq: string | null) {
	const { [story]: _, ...others } = read();
	const next = seq === null ? others : { ...others, [story]: seq };
	localStorage.setItem(namespacedKey(KEY), JSON.stringify(Object.fromEntries(Object.entries(next).slice(-MOST))));
	moved.set(story, (moved.get(story) ?? 0) + 1);
}
