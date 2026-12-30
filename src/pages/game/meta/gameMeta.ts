import { parse } from "$/app/people";

export interface ImageRef {
	blobSha256: string;
	label: string;
}
export type VariableType = "number" | "text" | "list";
export type Visibility = "public" | "witnesses" | "private" | "system";
export const visibilities: Visibility[] = ["public", "witnesses", "private", "system"];
export type Shown = "status" | "relation" | "bag" | "hidden";
export const shownAs: Shown[] = ["status", "relation", "bag", "hidden"];
export interface GameVariable {
	key: string;
	type: VariableType;
	initial: string;
	min?: number;
	max?: number;
	show: Shown;
	visibility?: Visibility;
	ownerPersonId?: string;
}
export interface Condition {
	variable: string;
	op: ">=" | "<=" | "==" | "has";
	value: number | string;
}
export interface GameScene {
	id: string;
	title: string;
	place: string | null;
	when: Condition[];
	brief: string;
	next: { sceneId: string; when: Condition[] }[];
	bgmCue?: string;
}
export interface GameEnding {
	id: string;
	title: string;
	when: Condition[];
	order: number;
}
export interface GameMeta {
	variables: GameVariable[];
	scenes: GameScene[];
	endings: GameEnding[];
	backgrounds: Record<string, ImageRef>;
	placeAliases: Record<string, string>;
	placeBgmCues: Record<string, string>;
}

const object = (value: unknown): Record<string, unknown> => (value && typeof value === "object" && !Array.isArray(value) ? (value as Record<string, unknown>) : {});
const list = <T>(value: unknown): T[] => (Array.isArray(value) ? value.filter(x => x && typeof x === "object") : []);
const words = (value: unknown) => Object.fromEntries(Object.entries(object(value)).filter((entry): entry is [string, string] => typeof entry[1] === "string"));
const SHA = /^[0-9a-f]{64}$/;
export const isImage = (value: unknown): value is ImageRef => SHA.test(String(object(value).blobSha256));

/** The game settings of a story. A story without any is played as talk alone. The engine checks what is saved, so this only has to survive what others wrote. */
export function gameOf(story: { metaJson: string }): GameMeta {
	const game = object(parse(story.metaJson).game);
	return {
		variables: list<GameVariable>(game.variables).filter(v => typeof v.key === "string"),
		scenes: list<GameScene>(game.scenes),
		endings: list<GameEnding>(game.endings),
		backgrounds: Object.fromEntries(Object.entries(object(game.backgrounds)).filter((entry): entry is [string, ImageRef] => isImage(entry[1]))),
		placeAliases: words(game.placeAliases),
		placeBgmCues: words(game.placeBgmCues),
	};
}
export const canonical = (game: GameMeta, place: string) => game.placeAliases[place.trim()] ?? place.trim();

/** A change to some of the settings. The rest, also what this version does not know, stays. */
export const withGame = (story: { metaJson: string }, change: Partial<GameMeta>) => ({ game: { ...object(parse(story.metaJson).game), ...change, version: 1 } });

/** The things in a bag. */
export function itemsOf(valueJson: string): string[] {
	try {
		const value: unknown = JSON.parse(valueJson);
		const items: unknown = typeof value === "string" ? JSON.parse(value) : value;
		return Array.isArray(items) ? items.map(String) : [];
	} catch {
		return [];
	}
}
