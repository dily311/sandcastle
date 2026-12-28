import type { StoryLengthV1 as Length, StoryRecordV1_Serialize as Story } from "$/lib/bindings";

/** Another way a story went, or the one it came from. */
export interface Fork {
	story: Story;
	/** The number of the entry it leaves this story at. */
	at: number;
	/** That entry. */
	seq: string;
	/** The story this one left, going on without it. */
	origin: boolean;
}
/** Every way to another story of the family that can be seen from the line of `story`: its own branches, those of what it inherited, and where it left itself. */
export function forksOf(story: Story, parentOf: (story: Story) => Story | undefined, childrenOf: (id: string) => Story[], lengths: Map<string, Length>): Fork[] {
	const at = (one: Story) => Math.max(1, lengths.get(one.id)?.forkedAt ?? 1);
	const found: Fork[] = [];
	/** What comes after this number is not part of the line. */
	let reach = Infinity;
	let last = "0";
	let from: Story | null = null;
	for (let one: Story | undefined = story; one; [from, one] = [one, parentOf(one)]) {
		if (from) {
			if (at(from) < reach) [reach, last] = [at(from), from.forkSeq ?? "0"];
			found.push({ story: one, at: reach, seq: last, origin: true });
		}
		for (const child of childrenOf(one.id)) if (child.id !== from?.id && at(child) <= reach) found.push({ story: child, at: at(child), seq: child.forkSeq ?? "0", origin: false });
	}
	return found.sort((a, b) => a.at - b.at || Number(b.origin) - Number(a.origin) || Number(BigInt(a.story.createdAtMs) - BigInt(b.story.createdAtMs)));
}
