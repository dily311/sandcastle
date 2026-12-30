import type { StoryRecordV1_Serialize as Story, StoryVariableV1 as Value } from "$/lib/bindings";
import type { AppState } from "$/app/state.svelte";
import { gameOf, itemsOf, type Shown } from "./meta/gameMeta";

const textOf = (json: string): string => {
	const value: unknown = JSON.parse(json);
	return value === null ? "" : typeof value === "string" ? value : String(value);
};

/** The values of a game as they are now, and only those the person played would know. */
export function createValues(app: AppState, story: () => Story, stamp: () => unknown) {
	let values = $state.raw<Value[]>([]);
	const game = $derived(gameOf(story()));
	$effect(() => {
		void [stamp(), story().metaJson, app.personaEpoch];
		if (!game.variables.length) return void (values = []);
		let live = true;
		app.commands.storyVariablesV1(story().id, null, "scene").then(
			found => live && (values = found.variables.filter(v => v.knownToPlayer)),
			() => {}, // What was shown last stays until the next change.
		);
		return () => (live = false);
	});
	const shown = (where: Shown) => game.variables.filter(v => v.show === where).flatMap(v => { const now = values.find(x => x.key === v.key); return now ? [{ ...v, json: now.valueJson }] : []; });
	return {
		get status() {
			return shown("status").map(v => ({ key: v.key, text: textOf(v.json) })).filter(v => v.text);
		},
		get relations() {
			return shown("relation").map(v => ({ key: v.key, text: textOf(v.json) })).filter(v => v.text);
		},
		get bags() {
			return shown("bag").map(v => ({ key: v.key, items: itemsOf(v.json) }));
		},
	};
}
