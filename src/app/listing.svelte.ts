import type { StoryRecordV1_Serialize as Story } from "$/lib/bindings";
import { language } from "$/i18n/index.svelte";

export const sorts = ["recent", "title", "created"] as const;
export type Sort = (typeof sorts)[number];

/** Expects `stories` newest first, which is how the app keeps them. */
export function sorted(stories: Story[], sort: Sort): Story[] {
	if (sort === "title") return stories.toSorted((a, b) => a.title.localeCompare(b.title, language()));
	if (sort === "created") return stories.toSorted((a, b) => Number(b.createdAtMs) - Number(a.createdAtMs));
	return stories;
}

const KEY = "sandcastle.storyList";
const normal = { grouped: false, character: null as string | null, sort: "recent" as Sort };

/** How the sidebar shows its list. Remembered on this device. */
export function createStoryView() {
	const view = $state({ ...normal });
	try {
		const saved = JSON.parse(localStorage.getItem(KEY) ?? "{}");
		view.grouped = saved.grouped === true;
		view.character = typeof saved.character === "string" ? saved.character : null;
		view.sort = sorts.find(s => s === saved.sort) ?? "recent";
	} catch {
		localStorage.removeItem(KEY);
	}
	return {
		get grouped() {
			return view.grouped;
		},
		get character() {
			return view.character;
		},
		get sort() {
			return view.sort;
		},
		get changed() {
			return view.grouped || view.character !== null || view.sort !== "recent";
		},
		set(patch: Partial<typeof normal>) {
			Object.assign(view, patch);
			localStorage.setItem(KEY, JSON.stringify(view));
		},
		reset() {
			this.set(normal);
		},
	};
}
