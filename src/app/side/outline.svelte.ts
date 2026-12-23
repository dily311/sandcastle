import { untrack } from "svelte";
import type { OutlineChapterV1 as Chapter, OutlineEntryV1 as Entry, StoryRecordV1_Serialize as Story } from "$/lib/bindings";
import { t } from "$/i18n/index.svelte";
import { showError } from "$/ui/notices.svelte";
import type { AppState } from "../state.svelte";

export type { Chapter, Entry };
/** What is looked for in the contents. `hits` fit whatever their words are. */
export interface Search {
	query: string;
	only: string[] | null;
	hits: string[];
}
const everything: Search = { query: "", only: null, hits: [] };
interface Part {
	entries: Entry[];
	next: string | null;
}
const PAGE = 200;

/**
 * The chapters of a story, and the entries of those that are open, a page at a time. Follows what is written.
 * With something to look for, entries of all chapters come as one list.
 */
export function createOutline(app: AppState, story: () => Story, open: () => string[] = () => [], search: () => Search | null = () => null) {
	let chapters = $state.raw<Chapter[]>([]);
	let loaded = $state(false);
	let parts = $state.raw(new Map<string, Part>());
	let found = $state.raw<(Part & { chapters: Chapter[] }) | null>(null);
	let asked = 0;

	const get = (chapterSeq: string | null, limit: number, afterSeq: string | null = null, { query, only, hits } = everything) =>
		app.commands.storyOutlineV1({ storyId: story().id, chapterSeq, afterSeq, limit, query, onlySeqs: only, hitSeqs: hits });
	/** As much as was there before, so that nothing folds away when something is written. */
	async function read(chapter: string | null, most: number, sought?: Search): Promise<Part & { chapters: Chapter[] }> {
		const first = await get(chapter, PAGE, null, sought);
		const { entries } = first;
		let { next } = first;
		while (next && entries.length < most) {
			const more = await get(chapter, PAGE, next, sought);
			entries.push(...more.entries);
			next = more.next;
		}
		return { entries, next, chapters: first.chapters };
	}
	async function attempt(work: () => Promise<void>) {
		try {
			await work();
		} catch (error) {
			showError(t("error.load"), error);
		}
	}
	const stamp = $derived(`${app.changes}:${story().id}:${story().updatedAtMs}`);
	$effect(() => {
		void stamp;
		untrack(
			() =>
				void attempt(async () => {
					const mine = ++asked;
					const fresh = await get(null, 0);
					const kept = await Promise.all([...parts].filter(([seq]) => fresh.chapters.some(c => c.seq === seq)).map(async ([seq, part]) => [seq, await read(seq, part.entries.length)] as const));
					if (mine !== asked) return;
					chapters = fresh.chapters;
					parts = new Map(kept);
					loaded = true;
				}),
		);
	});
	$effect(() => {
		if (!loaded) return;
		const missing = open().filter(seq => !parts.has(seq) && chapters.some(c => c.seq === seq));
		for (const seq of missing) {
			untrack(() => (parts = new Map(parts).set(seq, { entries: [], next: null })));
			void attempt(async () => {
				const part = await read(seq, 0);
				parts = new Map(parts).set(seq, part);
			});
		}
	});
	let looked = 0;
	$effect(() => {
		void stamp;
		const sought = search();
		const mine = ++looked;
		if (!sought) return void (found = null);
		const wait = setTimeout(() => void attempt(async () => {
			const result = await read(null, 0, sought);
			if (mine === looked) found = result;
		}), 150);
		return () => clearTimeout(wait);
	});

	return {
		get chapters() {
			return chapters;
		},
		get loaded() {
			return loaded;
		},
		/** What was found, or null while nothing is looked for. */
		get found() {
			return found;
		},
		entriesOf: (seq: string): Part => parts.get(seq) ?? { entries: [], next: null },
		more: (seq: string) =>
			attempt(async () => {
				const part = parts.get(seq);
				if (!part?.next) return;
				const { entries, next } = await get(seq, PAGE, part.next);
				parts = new Map(parts).set(seq, { entries: [...part.entries, ...entries], next });
			}),
		moreFound: () =>
			attempt(async () => {
				const [before, sought] = [found, search()];
				if (!before?.next || !sought) return;
				const { entries, next } = await get(null, PAGE, before.next, sought);
				if (found === before) found = { ...before, entries: [...before.entries, ...entries], next };
			}),
	};
}
