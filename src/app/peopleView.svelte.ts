import type { PersonRecordV1_Serialize as Person } from "$/lib/bindings";
import { t } from "$/i18n/index.svelte";
import type { Setting } from "$/ui/FilterMenu.svelte";
import { byName } from "./listing.svelte";
import { isFavorite, tagsOf } from "./people";
import { taglineOf } from "./profile";
import type { AppState } from "./state.svelte";

const KEY = "sandcastle.peopleList";
const sorts = ["name", "met", "created"] as const;
const normal = { sort: "name" as (typeof sorts)[number], tag: null as string | null };
export const peopleKinds = ["all", "favorite"] as const;

function read(): typeof normal {
	try {
		const saved = JSON.parse(localStorage.getItem(KEY) ?? "{}");
		return { sort: sorts.find(s => s === saved.sort) ?? normal.sort, tag: typeof saved.tag === "string" ? saved.tag : null };
	} catch {
		return { ...normal };
	}
}

/** Finds and sorts characters. How it does so is remembered on this device. */
export function createPeopleView(app: AppState, query: () => string) {
	let now = $state.raw(read());
	let kind = $state<(typeof peopleKinds)[number]>("all");
	function set(patch: Partial<typeof normal>) {
		now = { ...now, ...patch };
		localStorage.setItem(KEY, JSON.stringify(now));
	}
	const all = $derived(app.people.filter(p => p.kind === "character"));
	const tags = $derived([...new Set(all.flatMap(tagsOf))].toSorted(byName));
	/** None, when nobody has the remembered one any more. */
	const tag = $derived(tags.find(one => one === now.tag));
	const words = $derived(query().trim().toLocaleLowerCase());
	const met = $derived.by(() => {
		const last = new Map<string, number>();
		// Newest first.
		for (const story of app.stories) for (const id of app.castOf(story.id)) if (!last.has(id)) last.set(id, Number(story.updatedAtMs));
		return last;
	});
	const order: Record<(typeof sorts)[number], (a: Person, b: Person) => number> = {
		name: () => 0,
		met: (a, b) => (met.get(b.id) ?? 0) - (met.get(a.id) ?? 0),
		created: (a, b) => Number(b.createdAtMs) - Number(a.createdAtMs),
	};
	const found = $derived(
		all
			.filter(p => (kind === "all" || isFavorite(p)) && (!tag || tagsOf(p).includes(tag)) && `${p.name} ${taglineOf(p)} ${tagsOf(p).join(" ")}`.toLocaleLowerCase().includes(words))
			.toSorted((a, b) => order[now.sort](a, b) || byName(a.name, b.name)),
	);
	const settings = $derived<Setting[]>([
		{ id: "tag", label: t("people.tag"), choices: [{ label: t("people.anyTag"), checked: !tag, pick: () => set({ tag: null }) }, ...tags.map(one => ({ label: one, checked: one === tag, pick: () => set({ tag: one }) }))] },
		{ id: "sort", label: t("stories.sort"), choices: sorts.map(sort => ({ label: t(`people.sort.${sort}`), checked: sort === now.sort, pick: () => set({ sort }) })) },
	]);
	return {
		get all() {
			return all;
		},
		get found() {
			return found;
		},
		get settings() {
			return settings;
		},
		/** Undefined while everything is as usual. */
		get onreset() {
			return now.sort !== normal.sort || tag ? () => set(normal) : undefined;
		},
		get kind() {
			return kind;
		},
		set kind(next) {
			kind = next;
		},
	};
}
