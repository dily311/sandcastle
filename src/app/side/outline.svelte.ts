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
	chapterSeq?: string | null;
}
export interface RestoreCounts {
	chapters?: Record<string, number>;
	found?: number;
}
const everything: Search = { query: "", only: null, hits: [], chapterSeq: null };
interface Part {
	entries: Entry[];
	next: string | null;
}
const PAGE = 200;

/**
 * The chapters of a story, and the entries of those that are open, a page at a time. Follows what is written.
 * With something to look for, entries of all chapters come as one list.
 */
export function createOutline(
	app: AppState,
	story: () => Story,
	open: () => string[] = () => [],
	search: () => Search | null = () => null,
	restoreCounts: () => RestoreCounts | null = () => null,
) {
	let chapters = $state.raw<Chapter[]>([]);
	let loaded = $state(false);
	let parts = $state.raw(new Map<string, Part>());
	let found = $state.raw<(Part & { chapters: Chapter[] }) | null>(null);
	let asked = 0;

	const get = (chapterSeq: string | null, limit: number, afterSeq: string | null = null, { query, only, hits } = everything) =>
		app.commands.storyOutlineV1({ storyId: story().id, chapterSeq, afterSeq, limit, query, onlySeqs: only, hitSeqs: hits });
	/** As much as was there before, so that nothing folds away when something is written. */
	async function read(chapter: string | null, most: number, sought?: Search): Promise<Part & { chapters: Chapter[] }> {
		const targetChapter = sought?.chapterSeq ?? chapter;
		const first = await get(targetChapter, PAGE, null, sought);
		const { entries } = first;
		let { next } = first;
		while (next && entries.length < most) {
			const more = await get(targetChapter, PAGE, next, sought);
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
	const stamp = $derived(`${app.personaEpoch}:${app.changes}:${story().id}:${story().updatedAtMs}`);
	$effect(() => {
		void stamp;
		untrack(
			() =>
				void attempt(async () => {
					const mine = ++asked;
					const storyId = story().id;
					const fresh = await get(null, 0);
					if (mine !== asked || story().id !== storyId) return;
					const restored = restoreCounts()?.chapters ?? {};
					const kept = await Promise.all(
						[...parts]
							.filter(([seq]) => fresh.chapters.some(c => c.seq === seq))
							.map(async ([seq, part]) => [seq, await read(seq, Math.max(part.entries.length, restored[seq] ?? 0))] as const),
					);
					if (mine !== asked || story().id !== storyId) return;
					chapters = fresh.chapters;
					parts = new Map(kept);
					loaded = true;
				}),
		);
	});
	$effect(() => {
		if (!loaded) return;
		const missing = open().filter(seq => !parts.has(seq) && chapters.some(c => c.seq === seq));
		const restored = restoreCounts()?.chapters ?? {};
		for (const seq of missing) {
			const mine = asked;
			const storyId = story().id;
			const minCount = restored[seq] ?? 0;
			untrack(() => (parts = new Map(parts).set(seq, { entries: [], next: null })));
			void attempt(async () => {
				const part = await read(seq, minCount);
				if (mine !== asked || story().id !== storyId) return;
				parts = new Map(parts).set(seq, part);
			});
		}
	});
	let looked = 0;
	$effect(() => {
		void stamp;
		const sought = search();
		const mine = ++looked;
		const generation = asked;
		const storyId = story().id;
		if (!sought) return void (found = null);
		const minFound = restoreCounts()?.found ?? 0;
		const wait = setTimeout(
			() =>
				void attempt(async () => {
					const result = await read(null, minFound, sought);
					if (mine === looked && generation === asked && story().id === storyId) found = result;
				}),
			150,
		);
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
		loadedCounts: (): Record<string, number> => Object.fromEntries([...parts].map(([seq, part]) => [seq, part.entries.length])),
		foundCount: (): number => found?.entries.length ?? 0,
		more: (seq: string) =>
			attempt(async () => {
				const mine = asked;
				const storyId = story().id;
				const part = parts.get(seq);
				if (!part?.next) return;
				const { entries, next } = await get(seq, PAGE, part.next);
				if (mine !== asked || story().id !== storyId || parts.get(seq) !== part) return;
				parts = new Map(parts).set(seq, { entries: [...part.entries, ...entries], next });
			}),
		moreFound: () =>
			attempt(async () => {
				const mine = asked;
				const mineLooked = looked;
				const storyId = story().id;
				const [before, sought] = [found, search()];
				if (!before?.next || !sought) return;
				const { entries, next } = await get(sought.chapterSeq ?? null, PAGE, before.next, sought);
				if (mine === asked && mineLooked === looked && story().id === storyId && found === before) {
					found = { ...before, entries: [...before.entries, ...entries], next };
				}
			}),
	};
}
