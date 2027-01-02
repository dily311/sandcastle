import type { StoryGameStateV1 as State, StoryRecordV1_Serialize as Story } from "$/lib/bindings";
import type { AppState } from "$/app/state.svelte";
import { gameOf } from "./meta/gameMeta";

const NOTHING: State = { place: null, sceneId: null, endings: [] };

/** The scene that is on and the endings this branch has come to, as the engine reads them out of the story. */
export function createProgress(app: AppState, story: () => Story) {
	let now = $state.raw<State>(NOTHING);
	const plays = $derived.by(() => { const game = gameOf(story()); return game.scenes.length + game.endings.length > 0; });
	$effect(() => {
		const { id, metaJson, updatedAtMs } = story();
		void [metaJson, updatedAtMs, app.changes, app.personaEpoch];
		if (!plays) return void (now = NOTHING);
		let live = true;
		app.commands.storyGameStateV1(id).then(
			found => live && (now = found),
			() => {}, // What was known last stays until the next change.
		);
		return () => (live = false);
	});
	return {
		get now() {
			return now;
		},
	};
}
