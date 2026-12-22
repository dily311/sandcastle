import { SvelteMap } from "svelte/reactivity";

interface Draft {
	text: string;
	pictures: string[];
}
const KEY = "sandcastle.unsent";
const EMPTY: Draft = { text: "", pictures: [] };

/** What was typed and not sent yet, by story or by a phone room in one. Leaving the page or the app keeps it. */
export function createUnsent() {
	const drafts = new SvelteMap<string, Draft>();
	try {
		for (const [key, { text, pictures }] of Object.entries(JSON.parse(localStorage.getItem(KEY) ?? "{}")) as [string, Partial<Draft>][]) drafts.set(key, { text: String(text ?? ""), pictures: Array.isArray(pictures) ? pictures.map(String) : [] });
	} catch {
		localStorage.removeItem(KEY);
	}
	const keep = () => localStorage.setItem(KEY, JSON.stringify(Object.fromEntries(drafts)));
	function put(key: string, change: Partial<Draft>) {
		const next = { ...(drafts.get(key) ?? EMPTY), ...change };
		if (next.text || next.pictures.length) drafts.set(key, next);
		else drafts.delete(key);
		keep();
	}
	return {
		get: (key: string) => drafts.get(key)?.text ?? "",
		set: (key: string, text: string) => put(key, { text }),
		pictures: (key: string) => drafts.get(key)?.pictures ?? EMPTY.pictures,
		attach: (key: string, pictures: string[]) => put(key, { pictures }),
		/** Forgets what belongs to stories that are gone. */
		prune(stories: string[]) {
			const gone = [...drafts.keys()].filter(key => !stories.includes(key.split("/")[0]));
			for (const key of gone) drafts.delete(key);
			if (gone.length) keep();
		},
	};
}
