import type { MemoryItemKindV1 as Kind, MemorySnapshotV1_Serialize as Snapshot, MemorySummariesV1 as Summaries } from "$/lib/bindings";

/** One thing remembered, whatever table it is kept in. */
export interface Memory {
	kind: Kind;
	id: string;
	title: string;
	text: string;
	/** What an edit changes. */
	editable: string;
	detail: string;
	who: string[];
	/** Which entry it comes from. "0" when it was written by hand. */
	seq: string;
	date: string;
	pinned: boolean;
	hidden: boolean;
	/** Ended or replaced. Kept, but no longer recalled. */
	over: boolean;
	group: "recent" | "summaries" | "knowledge" | "feelings";
	topic: string;
}

/** What one person may know. Being there is not the only way: they may have been told later. */
export interface Known {
	person: string;
	snapshot: Snapshot;
	summaries: Summaries;
}
export function memoriesOf(snapshot: Snapshot, known: Known[]): Memory[] {
	const all = known.map(k => k.summaries);
	const knowers = new Map<string, string[]>();
	for (const { person, snapshot: own, summaries } of known) {
		for (const { id } of [...own.shortTermNotes, ...own.worldFacts, ...summaries.episodes, ...summaries.arcBlocks]) knowers.set(id, [...(knowers.get(id) ?? []), person]);
	}
	const withKnowers = (m: Memory): Memory => ({ ...m, who: [...new Set([...m.who, ...(knowers.get(m.id) ?? [])])] });
	const flags = (m: { pinned: boolean; suppressed: boolean; status: string }) => ({ pinned: m.pinned, hidden: m.suppressed, over: ["stale", "expired", "cancelled"].includes(m.status) });
	const found: Memory[] = [
		...snapshot.shortTermNotes.map((m): Memory => ({ kind: "short_term_note", id: m.id, title: "", text: m.body, editable: m.body, detail: "", who: m.witnessIds, seq: m.originSeq, date: "", group: "recent", topic: m.noteKey, ...flags(m) })),
		...all.flatMap(s => [...s.episodes.map(m => ["episode", m] as const), ...s.arcBlocks.map(m => ["arc_block", m] as const)]).map(([kind, m]): Memory => ({ kind, id: m.id, title: m.title, text: m.summary, editable: m.summary, detail: "", who: m.witnessIds, seq: m.startSeq, date: m.storyDate, group: "summaries", topic: m.lineageId, ...flags(m) })),
		...snapshot.worldFacts.map((m): Memory => ({ kind: "world_fact", id: m.id, title: "", text: m.title, editable: m.title, detail: m.detail, who: m.witnessIds, seq: m.originSeq, date: m.storyDate, group: "knowledge", topic: m.factKey, ...flags(m) })),
		...snapshot.beliefs.map((m): Memory => ({ kind: "character_belief", id: m.id, title: "", text: m.value, editable: m.value, detail: m.detail, who: [m.ownerId], seq: m.originSeq, date: "", group: "knowledge", topic: m.topicKey, ...flags(m) })),
		...snapshot.characterMemories.map((m): Memory => ({ kind: "character_memory", id: m.id, title: "", text: m.summary, editable: m.summary, detail: [m.emotion, m.tension].filter(Boolean).join(" · "), who: [m.ownerId], seq: m.originSeq, date: m.storyDate, group: "feelings", topic: m.topicKey, ...flags(m) })),
	];
	const seen = new Set<string>();
	return found.filter(m => !seen.has(`${m.kind}:${m.id}`) && seen.add(`${m.kind}:${m.id}`)).map(withKnowers).sort((a, b) => Number(BigInt(b.seq) - BigInt(a.seq)));
}
