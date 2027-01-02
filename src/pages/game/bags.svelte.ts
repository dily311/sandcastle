import type { StoryRecordV1_Serialize as Story, StoryVariableV1 as Value } from "$/lib/bindings";
import type { AppState } from "$/app/state.svelte";
import { gameOf, itemsOf } from "./meta/gameMeta";

/** What the person played carries now. */
export function createBags(app: AppState, story: () => Story) {
	let values = $state.raw<Value[]>([]);
	const bags = $derived(gameOf(story()).variables.filter(v => v.show === "bag"));
	$effect(() => {
		void [app.changes, story().metaJson, app.personaEpoch];
		if (!bags.length) return void (values = []);
		let live = true;
		app.commands.storyVariablesV1(story().id, null, "scene").then(
			found => live && (values = found.variables),
			() => {}, // What was shown last stays until the next change.
		);
		return () => (live = false);
	});
	return {
		get all() {
			return bags.flatMap(({ key }) => { const now = values.find(v => v.key === key); return now?.knownToPlayer ? [{ key, items: itemsOf(now.valueJson) }] : []; });
		},
	};
}
