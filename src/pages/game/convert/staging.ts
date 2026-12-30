import type { StageDirectCueV1 as Told } from "$/lib/bindings";
import type { ImageRef } from "../meta/gameMeta";
import { cueAt, type Mark, type StageCue, type StageDirection } from "../vn/direction";
import { beatsOf } from "../vn/beats";
import type { Unit } from "../vn/vnParser";

/** An entry as the model is shown it: its parts, and where each begins. */
export const linesOf = (units: Unit[]) => beatsOf(units, () => true).map(({ text, at }) => ({ text, at }));

const byPlace = (cues: StageCue[]) => cues.toSorted((a, b) => a.textOffset - b.textOffset);
const wrap = (mark: Mark, cues: StageCue[]): StageDirection => ({ version: 1, textHash: mark.textHash, swipe: mark.activeSwipe, cues: byPlace(cues) });
/** Set by the person's hand. Nothing else moves these. */
export const lockedOf = (stage: StageDirection | null) => stage?.cues.filter(c => c.locked) ?? [];
/** Whether a model staged it before. One that found nothing to change left it empty. */
export const isMade = (stage: StageDirection | null) => !!stage && (!stage.cues.length || stage.cues.some(c => !c.locked));

/** Puts what a model said into an entry. It begins as the one before it ended, so that each entry can be shown by itself. */
export function stageFrom(told: Told[], lines: { at: number }[], mark: Mark, old: StageDirection | null, before: Partial<StageCue>, backgrounds: Record<string, ImageRef>): StageDirection {
	const locked = lockedOf(old);
	const cues = new Map<number, StageCue>();
	if (before.background || before.characters) cues.set(0, { textOffset: 0, ...(before.background && { background: before.background }), ...(before.characters && { characters: before.characters }) });
	for (const { line, background, people, cut } of told) {
		const at = lines[line]?.at;
		if (at === undefined) continue;
		const image = background ? backgrounds[background] : undefined;
		cues.set(at, { ...cues.get(at), textOffset: at, ...(image && { background: image }), ...(people && { characters: people.map(({ personId, name, expression, position }) => ({ personId, name, expression, position: position as "left" | "center" | "right" })) }), transition: cut ? "cut" : "fade" });
	}
	return wrap(mark, [...[...cues.values()].filter(c => !locked.some(l => l.textOffset === c.textOffset)), ...locked]);
}
/** How the stage stands after the last word of an entry. */
export function standing(stage: StageDirection | null, before: Partial<StageCue>): Partial<StageCue> {
	const { background, characters } = cueAt(stage, Infinity);
	return { background: background ?? before.background, characters: characters ?? before.characters };
}
/** One cue set by hand in place of whatever began at the same letter. Null takes it away. */
export function withCue(stage: StageDirection | null, mark: Mark, at: number, cue: Omit<StageCue, "textOffset" | "locked"> | null): StageDirection | null {
	const rest = stage?.cues.filter(c => c.textOffset !== at) ?? [];
	const next = wrap(mark, cue ? [...rest, { ...cue, textOffset: at, locked: true }] : rest);
	return next.cues.length ? next : null;
}
/** Only what the person set. */
export const handmade = (stage: StageDirection, mark: Mark): StageDirection | null => (lockedOf(stage).length ? wrap(mark, lockedOf(stage)) : null);
