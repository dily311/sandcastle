import type { StoryRecordV1_Serialize as Story } from "$/lib/bindings";
import { SvelteSet } from "svelte/reactivity";
import { language, t } from "$/i18n/index.svelte";
import type { Setting } from "$/ui/FilterMenu.svelte";
import { folderOf, isPinned } from "./people";
import type { AppState } from "./state.svelte";

export const sorts = ["recent", "title", "created"] as const;
export type Sort = (typeof sorts)[number];
/** Kinds of stories, apart from who is in them. */
export const kinds = ["all", "pinned", "branched"] as const;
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

const normal = {
	kind: "all" as (typeof kinds)[number],
	character: null as string | null,
	persona: null as string | null,
	group: "none" as (typeof groupings)[number],
	groupSort: "name" as (typeof groupSorts)[number],
	groupDescending: false,
	sort: "recent" as Sort,
	descending: true,
};
type StoryView = typeof normal;

function read(key: string): StoryView {
	try {
		const saved = JSON.parse(localStorage.getItem(key) ?? "{}");
		const sort = sorts.find(s => s === saved.sort) ?? normal.sort;
		const groupSort = groupSorts.find(s => s === saved.groupSort) ?? normal.groupSort;
		return {
			kind: kinds.find(k => k === saved.kind) ?? normal.kind,
			character: typeof saved.character === "string" ? saved.character : null,
			persona: typeof saved.persona === "string" ? saved.persona : null,
			group: groupings.find(g => g === saved.group) ?? normal.group,
			groupSort,
			groupDescending: typeof saved.groupDescending === "boolean" ? saved.groupDescending : startsDescending(groupSort),
			sort,
			descending: typeof saved.descending === "boolean" ? saved.descending : startsDescending(sort),
		};
	} catch {
		return { ...normal };
	}
}

/** Finds, sorts and groups the stories of a list. How it does so is remembered on this device under `key`. */
export function createStoryView(app: AppState, key: string, query: () => string) {
	let now = $state.raw(read(key));
	const folded = new SvelteSet<string>();
	function set(patch: Partial<StoryView>) {
		now = { ...now, ...patch };
		localStorage.setItem(key, JSON.stringify(now));
	}
	const people = (kind: string) => app.people.filter(p => p.kind === kind).toSorted((a, b) => byName(a.name, b.name));
	const characters = $derived(people("character"));
	const personas = $derived(people("persona"));
	/** Nobody, when the remembered one was deleted. */
	const character = $derived(characters.find(c => c.id === now.character));
	const persona = $derived(personas.find(p => p.id === now.persona));
	const words = $derived(query().trim().toLocaleLowerCase());
	const found = $derived(
		sorted(
			app.stories.filter(
				s =>
					(now.kind === "all" || (now.kind === "pinned" ? isPinned(s) : app.hasBranches(s.id))) &&
					(!character || app.castOf(s.id).includes(character.id)) &&
					(!persona || s.personaId === persona.id) &&
					`${s.title} ${words && app.preview(s.id)}`.toLocaleLowerCase().includes(words),
			),
			now.sort,
			now.descending,
		),
	);
	/** Whom a story is filed under: everyone who appears in it, its persona, or its folder. */
	const owners = (story: Story) => (now.group === "folder" ? [folderOf(story)] : now.group === "persona" ? [story.personaId ?? ""] : app.castOf(story.id));
	function grouped(stories: Story[]): StoryGroup[] {
		if (now.group === "none") return [];
		const filed = new Map<string, Story[]>();
		for (const story of stories) {
			const ids = owners(story).filter(id => (now.group === "folder" ? id : app.person(id)) && (now.group !== "character" || !character || id === character.id));
			for (const id of ids.length ? ids : [""]) filed.set(id, [...(filed.get(id) ?? []), story]);
		}
		const named = [...filed].filter(([id]) => id).map(([id, stories]) => ({ id, name: app.person(id)?.name ?? id, stories }));
		const rest = filed.get("");
		const nobody = t(now.group === "folder" ? "stories.noFolder" : now.group === "persona" ? "stories.noPersona" : "stories.noCast");
		return [...sortedGroups(named, now.groupSort, now.groupDescending), ...(rest ? [{ id: "", name: nobody, stories: rest }] : [])];
	}
	const directions = (descending: boolean, pick: (descending: boolean) => void) => [
		{ label: t("sort.descending"), checked: descending, pick: () => pick(true) },
		{ label: t("sort.ascending"), checked: !descending, pick: () => pick(false) },
	];
	const settings = $derived<Setting[]>([
		{ id: "kind", label: t("stories.filter"), choices: kinds.map(kind => ({ label: t(`stories.kind.${kind}`), checked: kind === now.kind, pick: () => set({ kind }) })) },
		{
			id: "character",
			label: t("stories.group.character"),
			choices: [{ label: t("stories.anyCharacter"), checked: !character, pick: () => set({ character: null }) }, ...characters.map(c => ({ label: c.name, checked: c === character, pick: () => set({ character: c.id }) }))],
		},
		{
			id: "persona",
			label: t("stories.group.persona"),
			choices: [{ label: t("stories.anyPersona"), checked: !persona, pick: () => set({ persona: null }) }, ...personas.map(p => ({ label: p.name, checked: p === persona, pick: () => set({ persona: p.id }) }))],
		},
		{ id: "group", separated: true, label: t("stories.group"), choices: groupings.map(group => ({ label: t(`stories.group.${group}`), checked: group === now.group, pick: () => set({ group }) })) },
		...(now.group === "none"
			? []
			: [
					{
						id: "groupSort",
						label: t("stories.groupSort"),
						choices: groupSorts.map(groupSort => ({ label: t(`stories.groupSort.${groupSort}`), checked: groupSort === now.groupSort, pick: () => set({ groupSort, groupDescending: startsDescending(groupSort) }) })),
						extra: directions(now.groupDescending, groupDescending => set({ groupDescending })),
					},
				]),
		{
			id: "sort",
			label: t("stories.sort"),
			choices: sorts.map(sort => ({ label: t(`stories.sort.${sort}`), checked: sort === now.sort, pick: () => set({ sort, descending: startsDescending(sort) }) })),
			extra: directions(now.descending, descending => set({ descending })),
		},
	]);
	const changed = $derived((Object.keys(normal) as (keyof StoryView)[]).some(k => now[k] !== normal[k]));
	return {
		get found() {
			return found;
		},
		get groups() {
			return grouped(found);
		},
		grouped,
		get character() {
			return character;
		},
		get settings() {
			return settings;
		},
		/** Undefined while everything is as usual. */
		get onreset() {
			return changed ? () => set(normal) : undefined;
		},
		isOpen: (group: string) => !folded.has(group),
		turn: (group: string) => void (folded.has(group) ? folded.delete(group) : folded.add(group)),
	};
}
