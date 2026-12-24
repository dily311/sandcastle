import { t } from "$/i18n/index.svelte";
import type { ChapterMarkerV1 as Chapter, EventRecordV1_Serialize as StoryEvent } from "$/lib/bindings";
import { isNote } from "../people";

export interface Entry {
	/** Counted over the whole story, as in the graph of branches. */
	number: number;
	seq: string;
	channel: string;
	words: string;
}
export interface Section {
	/** The chapter's own event, or "0" for what came before the first chapter. */
	seq: string;
	title: string;
	/** Finished chapters are followed by another one. */
	finished: boolean;
	entries: Entry[];
}
/** The words of an entry without marks and cards. */
export const plain = (text: string) =>
	text
		.replace(/<sticker>[^<]*<\/sticker>/gi, () => ` ${t("phone.sticker")} `)
		.replace(/<transfer\b[^>]*amount=["']?([\d,]+)[^>]*>/gi, (_, amount: string) => ` ${t("phone.money", { amount: Number(amount.replaceAll(",", "")).toLocaleString() })} `)
		.replace(/<call>/gi, () => ` ${t("call.title")} `)
		.replace(/<[^>]*>/g, " ")
		.replace(/[*_`#>]+/g, "")
		.replace(/\s+/g, " ")
		.trim();

export const isEntry = (e: StoryEvent) => !isNote(e.kind);

export function sectionsOf(events: StoryEvent[], chapters: Chapter[]): Section[] {
	const starts = [{ seq: "0", title: "", afterSeq: "0" }, ...chapters.toSorted((a, b) => Number(BigInt(a.afterSeq) - BigInt(b.afterSeq)) || Number(BigInt(a.seq) - BigInt(b.seq)))];
	const sections = starts.map((s, i): Section => ({ seq: s.seq, title: s.title, finished: i < starts.length - 1, entries: [] }));
	let at = 0;
	events.filter(isEntry).forEach((event, i) => {
		while (at + 1 < starts.length && BigInt(event.seq) > BigInt(starts[at + 1].afterSeq)) at++;
		sections[at].entries.push({ number: i + 1, seq: event.seq, channel: event.channel, words: plain(event.body) || (event.actorName ?? "") });
	});
	return sections[0].entries.length ? sections : sections.slice(1);
}

const LONG = 160;
/** What was said or happened last, short enough to stand under a title. */
export function lastWords(body: string): string {
	const line = body.split("\n").map(plain).filter(Boolean).at(-1) ?? "";
	return line.length <= LONG ? line : (line.match(/[^.!?…。]+[.!?…。]*["'”’」』)]*/gu)?.at(-1)?.trim() ?? line);
}
