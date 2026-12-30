import type { EventRecordV1_Serialize as StoryEvent, OutlineChapterV1 as Chapter, StoryRecordV1_Serialize as Story } from "$/lib/bindings";
import type { AppState } from "$/app/state.svelte";
import { stripTags } from "$/app/side/moments";
import { t } from "$/i18n/index.svelte";
import { showError } from "$/ui/notices.svelte";
import { gameOf } from "../meta/gameMeta";
import { hashOf } from "../vn/beats";
import { stageOf, type Mark, type StageCue, type StageDirection } from "../vn/direction";
import { unitsOf } from "../vn/vnParser";
import { handmade, isMade, linesOf, stageFrom, standing } from "./staging";

const AT_ONCE = 10;
const MOST_CHARS = 12_000;
const PAGE = 200;
interface Entry {
	event: StoryEvent;
	mark: Mark;
	stage: StageDirection | null;
	lines: { text: string; at: number }[];
}
/** Entries that go to the model together. Each group is one call. */
export function groupsOf<T extends { lines: { text: string }[] }>(entries: T[]): T[][] {
	const groups: T[][] = [];
	let chars = 0;
	for (const entry of entries) {
		const size = entry.lines.reduce((n, l) => n + l.text.length, 0);
		if (!groups.length || groups.at(-1)!.length >= AT_ONCE || chars + size > MOST_CHARS) {
			groups.push([]);
			chars = 0;
		}
		groups.at(-1)!.push(entry);
		chars += size;
	}
	return groups;
}

/** Stages a chapter with the pictures the story has. What is done is kept as it goes, so it can stop and go on later. */
export function createConverter(app: AppState, story: () => Story) {
	let chapters = $state.raw<Chapter[]>([]);
	let chosen = $state<string | null>(null);
	let entries = $state.raw<Entry[]>([]);
	let again = $state(false);
	let running = $state(false);
	let stopping = false;
	let missing = $state.raw<string[]>([]);
	let reads = 0;
	const { commands } = app;
	const left = $derived(entries.filter(e => again || !isMade(e.stage)));
	const calls = $derived(groupsOf(left).length);

	commands.storyOutlineV1({ storyId: story().id, chapterSeq: null, afterSeq: null, limit: 0, query: "", onlySeqs: null, hitSeqs: [] }).then(
		found => {
			chapters = found.chapters;
			if (found.chapters.length) void pick(found.chapters.at(-1)!.seq);
		},
		error => showError(t("error.load"), error),
	);
	/** Every entry of the chapter that is told in the scene, with its words as the stage parts them. */
	async function read(chapter: string): Promise<Entry[]> {
		const { id } = story();
		const seqs = new Set<string>();
		let after: string | null = null;
		do {
			const page: Awaited<ReturnType<typeof commands.storyOutlineV1>> = await commands.storyOutlineV1({ storyId: id, chapterSeq: chapter, afterSeq: after, limit: PAGE, query: "", onlySeqs: null, hitSeqs: [] });
			for (const e of page.entries) if (e.channel === "scene") seqs.add(e.seq);
			after = page.next;
		} while (after);
		const found: Entry[] = [];
		const last = [...seqs].at(-1);
		let from = [...seqs][0] ? (BigInt([...seqs][0]) - 1n).toString() : null;
		while (from !== null && last) {
			const { events } = await commands.storyTimelinePageV1({ storyId: id, channel: "scene", afterSeq: from, limit: PAGE });
			const mine = events.filter(e => seqs.has(e.seq));
			const looks = mine.length ? await commands.storyRenderEntriesV1({ storyId: id, streaming: false, entries: mine.map(e => ({ text: e.body, fromModel: e.kind !== "user", depth: 0 })) }) : [];
			for (const [i, event] of mine.entries()) {
				const [textHash, tries] = await Promise.all([hashOf(event.body), commands.storyListSwipesV1(id, event.seq)]);
				const mark = { textHash, activeSwipe: tries.find(one => one.isActive)?.swipeIndex ?? 0 };
				const lines = linesOf(unitsOf(looks[i] ?? [{ kind: "markdown", text: stripTags(event.body), props: {}, children: [] }], null));
				if (lines.some(l => l.text)) found.push({ event, mark, stage: stageOf(event, mark), lines });
			}
			const end = events.at(-1)?.seq;
			from = end && BigInt(end) < BigInt(last) ? end : null;
		}
		return found;
	}
	async function pick(chapter: string) {
		const mine = ++reads;
		chosen = chapter;
		entries = [];
		missing = [];
		try {
			const found = await read(chapter);
			if (mine === reads) entries = found;
		} catch (error) {
			if (mine === reads) showError(t("error.load"), error);
		}
	}
	async function put(entry: Entry, stage: StageDirection | null) {
		await commands.storyStageSetV1({ storyId: story().id, seq: entry.event.seq, swipe: entry.mark.activeSwipe, textHash: entry.mark.textHash, stageJson: stage && JSON.stringify(stage), ...app.fence() });
		entries = entries.map(e => (e.event.seq === entry.event.seq ? { ...e, stage } : e));
	}
	return {
		get chapters() {
			return chapters;
		},
		get chosen() {
			return chosen;
		},
		get total() {
			return entries.length;
		},
		get left() {
			return left.length;
		},
		get made() {
			return entries.filter(e => isMade(e.stage)).length;
		},
		get calls() {
			return calls;
		},
		get running() {
			return running;
		},
		get missing() {
			return missing;
		},
		get again() {
			return again;
		},
		set again(on: boolean) {
			again = on;
		},
		pick,
		stop: () => void (stopping = true),
		async start() {
			const choice = app.generation(story().id);
			if (!choice || running) return;
			running = true;
			stopping = false;
			const work = groupsOf(left);
			try {
				for (const group of work) {
					if (stopping) break;
					const { entries: told, missing: wanted } = await commands.stageDirectV1({ storyId: story().id, profileId: choice.profile.id, modelOverride: choice.model, entries: group.map(e => ({ seq: e.event.seq, lines: e.lines.map(l => l.text) })), ...app.fence() });
					missing = [...new Set([...missing, ...wanted])];
					const { backgrounds } = gameOf(story());
					for (const entry of group) {
						const at = entries.findIndex(e => e.event.seq === entry.event.seq);
						let before: Partial<StageCue> = {};
						for (const e of entries.slice(0, at)) before = standing(e.stage, before);
						await put(entry, stageFrom(told.find(x => x.seq === entry.event.seq)?.cues ?? [], entry.lines, entry.mark, entry.stage, before, backgrounds));
					}
				}
				if (!stopping) again = false;
			} catch (error) {
				showError(t("game.convertFailed"), error);
			}
			running = false;
			app.touch();
		},
		/** Takes away what a model staged. The words, and what was set by hand, stay. */
		async clear() {
			running = true;
			try {
				for (const entry of entries) if (isMade(entry.stage)) await put(entry, handmade(entry.stage!, entry.mark));
			} catch (error) {
				showError(t("error.save"), error);
			}
			running = false;
			app.touch();
		},
	};
}
