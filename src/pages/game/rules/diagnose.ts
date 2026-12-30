import { canonical, itemsOf, type Condition, type GameMeta, type GameVariable } from "../meta/gameMeta";

export type Trouble = "unknown" | "never" | "stuck" | "unreachable" | "noExit" | "noNext" | "sceneMusic" | "scenePlace" | "endingOpen" | "endingHidden";
export interface Finding {
	kind: Trouble;
	/** The scene, ending, or variable it is about. */
	name: string;
	/** What is wrong with it, by name. */
	about: string;
}
const number = (value: unknown) => (String(value).trim() !== "" && Number.isFinite(Number(value)) ? Number(value) : null);

export function holds(condition: Condition, variable: GameVariable, value = variable.initial): boolean {
	const [now, wanted] = [number(value), number(condition.value)];
	const both = now !== null && wanted !== null;
	if (condition.op === ">=") return both && now >= wanted;
	if (condition.op === "<=") return both && now <= wanted;
	if (condition.op === "==") return both ? now === wanted : value === String(condition.value);
	return variable.type === "list" ? itemsOf(JSON.stringify(value)).includes(String(condition.value)) : value.includes(String(condition.value));
}
/** Whether some values could make all of these true at once. */
export function possible(when: Condition[], variables: GameVariable[]): boolean {
	return [...new Set(when.map(c => c.variable))].every(key => {
		const variable = variables.find(v => v.key === key);
		if (!variable) return false;
		const mine = when.filter(c => c.variable === key);
		const exact = [...new Set(mine.filter(c => c.op === "==").map(c => String(c.value)))];
		if (exact.length > 1) return false;
		if (variable.type !== "number") return mine.every(c => c.op === "==" || c.op === "has");
		let [low, high] = [variable.min ?? -Infinity, variable.max ?? Infinity];
		for (const c of mine) {
			const value = number(c.value);
			if (value === null) return false;
			if (c.op !== "<=" && c.op !== "has") low = Math.max(low, value);
			if (c.op !== ">=" && c.op !== "has") high = Math.min(high, value);
		}
		return low <= high;
	});
}

/** What would keep a game from being played through. `music` is every name the story has music for. */
export function diagnose(game: GameMeta, music: string[]): Finding[] {
	const found: Finding[] = [];
	const say = (kind: Trouble, name: string, about = "") => {
		if (!found.some(f => f.kind === kind && f.name === name && f.about === about)) found.push({ kind, name, about });
	};
	const check = (name: string, when: Condition[]) => {
		for (const c of when) {
			const variable = game.variables.find(v => v.key === c.variable);
			if (!variable) say("unknown", name, c.variable);
			// Nothing but the person's hand changes a value the AI is not told.
			else if ((variable.visibility ?? "system") === "system" && !holds(c, variable)) say("stuck", name, c.variable);
		}
		if (when.every(c => game.variables.some(v => v.key === c.variable)) && !possible(when, game.variables)) say("never", name);
	};
	const nameOf = (id: string) => game.scenes.find(s => s.id === id)?.title || id;

	const reached = new Set<string>();
	/** A scene that may always begin takes the place of all the ones listed after it. */
	let taken = false;
	for (const scene of game.scenes) {
		if (!taken && possible(scene.when, game.variables)) reached.add(scene.id);
		taken ||= !scene.when.length && !scene.place;
	}
	for (const id of reached) for (const way of game.scenes.find(s => s.id === id)?.next ?? []) if (possible(way.when, game.variables) && game.scenes.some(s => s.id === way.sceneId)) reached.add(way.sceneId);

	for (const scene of game.scenes) {
		const name = scene.title || scene.id;
		check(name, scene.when);
		for (const way of scene.next) {
			check(name, way.when);
			if (!game.scenes.some(s => s.id === way.sceneId)) say("noNext", name, nameOf(way.sceneId));
		}
		if (!reached.has(scene.id)) say("unreachable", name);
		if (!scene.next.length && game.scenes.length > 1) say("noExit", name);
		if (scene.bgmCue && !music.includes(scene.bgmCue)) say("sceneMusic", name, scene.bgmCue);
		if (scene.place && !game.backgrounds[canonical(game, scene.place)]) say("scenePlace", name, scene.place);
	}
	for (const ending of game.endings) {
		const name = ending.title || ending.id;
		if (!ending.when.length) say("endingOpen", name);
		check(name, ending.when);
	}
	/** An earlier ending asking for less always holds first. */
	const sorted = game.endings.filter(e => e.when.length).toSorted((a, b) => a.order - b.order);
	for (const [i, later] of sorted.entries()) {
		const covers = sorted.slice(0, i).find(before => before.when.every(c => later.when.some(l => l.variable === c.variable && (JSON.stringify(l) === JSON.stringify(c) || (c.op === l.op && c.op === ">=" && Number(l.value) >= Number(c.value)) || (c.op === l.op && c.op === "<=" && Number(l.value) <= Number(c.value))))));
		if (covers) say("endingHidden", later.title || later.id, covers.title || covers.id);
	}
	return found;
}
/** Worth knowing, and nothing that has to be repaired. */
export const mild: Trouble[] = ["noExit", "scenePlace"];
