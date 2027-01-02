import type { Memory } from "./memories";

export interface Relation {
	between: [string, string];
	/** What one of them feels or believes about the other, newest first. */
	memories: Memory[];
	/** A few words for the line: the latest feeling. */
	label: string;
}
const LETTERS = 14;
/** Two people are tied by what one of them keeps in mind about the other. `memories` come newest first. */
export function relationsOf(people: { id: string; name: string }[], memories: Memory[]): Relation[] {
	const ties = new Map<string, Relation>();
	for (const memory of memories) {
		if (memory.kind !== "character_memory" && memory.kind !== "character_belief") continue;
		const [owner] = memory.who;
		const words = `${memory.text} ${memory.detail} ${memory.topic}`.toLowerCase();
		for (const other of people) {
			if (other.id === owner || !people.some(p => p.id === owner) || !other.name.trim() || !words.includes(other.name.trim().toLowerCase())) continue;
			const between = [owner, other.id].sort() as [string, string];
			const tie = ties.get(between.join()) ?? { between, memories: [], label: "" };
			tie.memories.push(memory);
			const feeling = memory.kind === "character_memory" ? memory.detail.split(" · ")[0] : "";
			tie.label ||= feeling.slice(0, LETTERS);
			ties.set(between.join(), tie);
		}
	}
	return [...ties.values()];
}
