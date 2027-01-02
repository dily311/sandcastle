import type { EventRecordV1_Serialize as StoryEvent, PersonRecordV1_Serialize as Person } from "$/lib/bindings";
import { assetsOf, parse } from "$/app/people";
import { isImage, type ImageRef } from "../meta/gameMeta";

export interface StageCharacter {
	personId: string;
	name: string;
	expression: string;
	position: "left" | "center" | "right";
}
export interface StageCue {
	textOffset: number;
	background?: ImageRef;
	cg?: ImageRef;
	characters?: StageCharacter[];
	transition?: "cut" | "fade";
	bgmCue?: string;
	locked?: boolean;
}
export interface StageDirection {
	version: 1;
	textHash: string;
	swipe: number;
	cues: StageCue[];
}
/** What an entry's words were hashed to, and which try they are. */
export interface Mark {
	textHash: string;
	activeSwipe: number;
}

/** How an entry is staged, when that was made for the very words it has now. */
export function stageOf(event: StoryEvent, mark: Mark | null): StageDirection | null {
	const stage = parse(event.metaJson).stage as Partial<StageDirection> | undefined;
	return mark && stage?.version === 1 && stage.textHash === mark.textHash && stage.swipe === mark.activeSwipe && Array.isArray(stage.cues) ? (stage as StageDirection) : null;
}
/** Everything set up to a place in the text. Each thing stays until something else takes its place. */
export function cueAt(stage: StageDirection | null, offset: number): Partial<StageCue> {
	const now: Partial<StageCue> = {};
	for (const cue of stage?.cues ?? []) {
		if (cue.textOffset > offset) break;
		if (isImage(cue.background)) now.background = cue.background;
		now.cg = isImage(cue.cg) ? cue.cg : undefined;
		if (Array.isArray(cue.characters)) now.characters = cue.characters;
		now.transition = cue.transition;
	}
	return now;
}
/** The picture of someone in a mood, or as they usually look. */
export const faceOf = (person: Person, mood: string) => {
	const { expressions, avatar } = assetsOf(person);
	const named = (label: string) => expressions.find(e => e.label.toLowerCase() === label.toLowerCase())?.blobSha256;
	return (mood && named(mood)) || named("neutral") || avatar;
};
