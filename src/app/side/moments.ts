import type { ChapterMarkerV1 as Chapter, EventRecordV1_Serialize as StoryEvent } from "$/lib/bindings";
import { CAUGHT_UP, CHAPTER } from "../people";

/** Story time that passes before what follows is something else. */
const GAP = 30 * 60_000;

/** Things that happened in one go: a scene, or a few messages. */
export interface Moment {
	/** The first entry, where a jump lands. */
	seq: string;
	/** The entry before it. A chapter or a branch that starts here goes on from there. */
	after: string;
	from: number;
	to: number;
	channel: string;
	title: string;
	/** Everyone who said or did something, in order of appearance. */
	who: string[];
}
export interface Section {
	/** The chapter's own event, or "0" for what came before the first chapter. */
	seq: string;
	title: string;
	/** Finished chapters are followed by another one. */
	finished: boolean;
	moments: Moment[];
}
/** The words of an entry without marks and cards. */
export const plain = (text: string) =>
	text
		.replace(/<[^>]*>/g, " ")
		.replace(/[*_`#>]+/g, "")
		.replace(/\s+/g, " ")
		.trim();

export const isEntry = (e: StoryEvent) => e.kind !== "variables" && e.kind !== CAUGHT_UP && e.kind !== CHAPTER;

export function sectionsOf(events: StoryEvent[], chapters: Chapter[]): Section[] {
	const starts = [{ seq: "0", title: "", afterSeq: "0" }, ...chapters.toSorted((a, b) => Number(BigInt(a.afterSeq) - BigInt(b.afterSeq)) || Number(BigInt(a.seq) - BigInt(b.seq)))];
	const sections = starts.map((s, i): Section => ({ seq: s.seq, title: s.title, finished: i < starts.length - 1, moments: [] }));
	let at = 0;
	let before: StoryEvent | undefined;
	for (const event of events.filter(isEntry)) {
		const from = at;
		while (at + 1 < starts.length && BigInt(event.seq) > BigInt(starts[at + 1].afterSeq)) at++;
		const { moments } = sections[at];
		const time = Number(event.atMs);
		const open = moments.at(-1);
		if (!open || at !== from || event.channel !== open.channel || event.kind === "transition" || Math.abs(time - open.to) >= GAP) {
			moments.push({ seq: event.seq, after: before?.seq ?? "0", from: time, to: time, channel: event.channel, title: plain(event.body) || (event.actorName ?? ""), who: event.actorId ? [event.actorId] : [] });
		} else {
			open.to = time;
			if (event.actorId && !open.who.includes(event.actorId)) open.who.push(event.actorId);
		}
		before = event;
	}
	return sections[0].moments.length ? sections : sections.slice(1);
}
