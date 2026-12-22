import type { StoryLengthV1 as Length, StoryRecordV1_Serialize as Story } from "$/lib/bindings";

export interface Lane {
	story: Story;
	lane: number;
	parent: number | null;
	/** The number of the entry it leaves its parent at, or of the first entry. */
	start: number;
	entries: number;
	/** The row it ends on. Half a row lower when nothing was added since it branched. */
	end: number;
}
/** One lane for each story of a family, the original first and every branch after its parent. */
export function lanesOf(root: Story, childrenOf: (id: string) => Story[], lengths: Map<string, Length>): Lane[] {
	const lanes: Lane[] = [];
	const at = (story: Story) => Math.max(1, lengths.get(story.id)?.forkedAt ?? 1);
	const walk = (story: Story, above: number[]) => {
		const lane = lanes.length;
		const start = lane ? at(story) : 1;
		// A branch of what a branch inherited leaves the line it was written on.
		const parent = above.findLast(i => lanes[i].start < start) ?? above[0] ?? null;
		const entries = Math.max(lengths.get(story.id)?.entries ?? 0, start);
		lanes.push({ story, lane, parent, start, entries, end: entries === start && parent !== null ? start + 0.5 : entries });
		for (const child of childrenOf(story.id).toSorted((a, b) => at(a) - at(b) || Number(BigInt(a.createdAtMs) - BigInt(b.createdAtMs)))) walk(child, [...above, lane]);
	};
	walk(root, []);
	return lanes;
}
/** Only where something happens: the start, every fork, and every end. */
export const rowsOf = (lanes: Lane[]): number[] => [...new Set([1, ...lanes.flatMap(l => [l.start, l.end])])].sort((a, b) => a - b);
