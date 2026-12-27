import type { StoryRecordV1_Serialize as Story } from "$/lib/bindings";
import { language } from "$/i18n/index.svelte";
import { isPinned } from "./people";

export const sorts = ["recent", "title", "created"] as const;
export type Sort = (typeof sorts)[number];
export const groupings = ["none", "folder", "character", "persona"] as const;
export const groupSorts = ["name", "recent", "count"] as const;

export const byName = (a: string, b: string) => a.localeCompare(b, language());
/** The direction people expect first: newest and largest, but names from the top. */
export const startsDescending = (sort: Sort | (typeof groupSorts)[number]) => sort !== "title" && sort !== "name";

const rising: Record<Sort, (a: Story, b: Story) => number> = {
	recent: (a, b) => Number(a.updatedAtMs) - Number(b.updatedAtMs),
	title: (a, b) => byName(a.title, b.title),
	created: (a, b) => Number(a.createdAtMs) - Number(b.createdAtMs),
};
/** Pinned stories stay on top, whatever the order. */
export function sorted(stories: Story[], sort: Sort, descending = startsDescending(sort)): Story[] {
	return stories.toSorted((a, b) => Number(isPinned(b)) - Number(isPinned(a)) || (descending ? -1 : 1) * rising[sort](a, b));
}

export interface StoryGroup {
	id: string;
	name: string;
	stories: Story[];
}
export function sortedGroups(groups: StoryGroup[], sort: (typeof groupSorts)[number], descending: boolean): StoryGroup[] {
	const latest = (g: StoryGroup) => Math.max(...g.stories.map(s => Number(s.updatedAtMs)));
	const compare = {
		name: (a: StoryGroup, b: StoryGroup) => byName(a.name, b.name),
		recent: (a: StoryGroup, b: StoryGroup) => latest(a) - latest(b),
		count: (a: StoryGroup, b: StoryGroup) => a.stories.length - b.stories.length,
	}[sort];
	return groups.toSorted((a, b) => (descending ? -1 : 1) * compare(a, b) || byName(a.name, b.name));
}

const KEY = "sandcastle.storyList";
const normal = {
	group: "none" as (typeof groupings)[number],
	groupSort: "name" as (typeof groupSorts)[number],
	groupDescending: false,
	character: null as string | null,
	/** "all", "branched", or the id of a persona. */
	only: "all",
	sort: "recent" as Sort,
	descending: true,
};
export type StoryView = typeof normal;

function read(): StoryView {
	try {
		const saved = JSON.parse(localStorage.getItem(KEY) ?? "{}");
		const sort = sorts.find(s => s === saved.sort) ?? normal.sort;
		const groupSort = groupSorts.find(s => s === saved.groupSort) ?? normal.groupSort;
		return {
			group: groupings.find(g => g === saved.group) ?? normal.group,
			groupSort,
			groupDescending: typeof saved.groupDescending === "boolean" ? saved.groupDescending : startsDescending(groupSort),
			only: typeof saved.only === "string" ? saved.only : normal.only,
			character: typeof saved.character === "string" ? saved.character : null,
			sort,
			descending: typeof saved.descending === "boolean" ? saved.descending : startsDescending(sort),
		};
	} catch {
		return { ...normal };
	}
}

/** How the list of stories is shown. Remembered on this device. */
export function createStoryView() {
	let view = $state.raw(read());
	return {
		get now() {
			return view;
		},
		get changed() {
			return (Object.keys(normal) as (keyof StoryView)[]).some(k => view[k] !== normal[k]);
		},
		set(patch: Partial<StoryView>) {
			view = { ...view, ...patch };
			localStorage.setItem(KEY, JSON.stringify(view));
		},
		reset() {
			this.set(normal);
		},
	};
}
