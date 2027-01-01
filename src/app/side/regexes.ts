import type { LibraryItemV1_Serialize as Item } from "$/lib/bindings";

export const placements = ["user_input", "ai_output", "world_info", "prompt"] as const;
export type Placement = (typeof placements)[number];
export interface Script {
	id: string;
	scriptName: string;
	findRegex: string;
	replaceString: string;
	placement: string[];
	disabled: boolean;
	markdownOnly: boolean;
	promptOnly: boolean;
	minDepth: number | null;
	maxDepth: number | null;
}
/** A script and where it is kept. One library item can hold many. */
export interface Row {
	item: Item;
	script: Script;
}
/** SillyTavern's own numbers for the same places. */
const numbered: Record<string, Placement> = { 1: "user_input", 2: "ai_output", 5: "world_info", 6: "prompt" };

export const blank = (): Script => ({ id: crypto.randomUUID(), scriptName: "", findRegex: "", replaceString: "", placement: ["ai_output"], disabled: false, markdownOnly: false, promptOnly: false, minDepth: null, maxDepth: null });

export function scriptsOf(item: Item): Script[] {
	try {
		const parsed = JSON.parse(item.dataJson);
		const data: unknown = item.kind === "preset" ? parsed.regexScripts ?? [] : parsed;
		return [data].flat().flatMap(raw => {
			if (!raw || typeof raw !== "object") return [];
			const script = { ...blank(), id: "", ...(raw as Partial<Script>) };
			return [{ ...script, placement: script.placement.map(p => numbered[p] ?? p) }];
		});
	} catch {
		return [];
	}
}
/** Older imports also made a standalone copy. Leave their embedded rules off until opted in. */
export interface PresetRegex {
	regexScripts: Script[];
	regexEnabled: boolean;
}
export function presetRegex(item: Item): PresetRegex {
	const regexScripts = scriptsOf(item);
	try {
		const enabled = JSON.parse(item.dataJson).regexEnabled;
		return { regexScripts, regexEnabled: typeof enabled === "boolean" ? enabled : !regexScripts.length };
	} catch {
		return { regexScripts, regexEnabled: true };
	}
}

/** Items to save so that they hold `rows` in this order. A script moved past the edge of its item joins the next one. */
export function regroup(items: Item[], rows: Row[]): { item: Item; scripts: Script[] }[] {
	let at = 0;
	const next = new Map(items.map(item => [item.id, [] as Script[]]));
	for (const { item, script } of rows) {
		at = Math.max(at, items.findIndex(i => i.id === item.id));
		next.get(items[at].id)!.push(script);
	}
	return items.map(item => ({ item, scripts: next.get(item.id)! })).filter(({ item, scripts }) => JSON.stringify(scripts) !== JSON.stringify(scriptsOf(item)));
}
