import type { PersonRecordV1_Serialize as Person, RoutineAtV1 as Routine, StoryRecordV1_Serialize as Story } from "$/lib/bindings";
import type { AppState } from "$/app/state.svelte";
import { t } from "$/i18n/index.svelte";
import { showError } from "$/ui/notices.svelte";
import type { Timeline } from "$/pages/story/timeline.svelte";
import { canonical, type GameMeta } from "../meta/gameMeta";
import type { Player } from "../player.svelte";

export interface Spot {
	name: string;
	picture: string | null;
	/** Whose day brings them here at this hour. They are only likely to be met, and saw nothing yet. */
	people: { person: Person; doing: string }[];
}
/** Every place the game, the days of its people, and the story itself name. */
export function spotsOf(game: GameMeta, routines: Routine[], told: string[], personOf: (id: string) => Person | undefined): Spot[] {
	const names = new Set([...Object.keys(game.backgrounds), ...Object.keys(game.placeBgmCues), ...game.scenes.flatMap(s => s.place ?? []), ...routines.map(r => r.place), ...told].map(name => canonical(game, name)).filter(Boolean));
	return [...names].map(name => ({
		name,
		picture: game.backgrounds[name]?.blobSha256 ?? null,
		people: routines.filter(r => r.place && canonical(game, r.place) === name && r.status !== "sleep").flatMap(r => { const person = personOf(r.personId); return person ? [{ person, doing: r.label }] : []; }),
	}));
}

/** The places of a story now, and going to one of them. No model is asked. */
export function createPlaces(app: AppState, story: () => Story, timeline: Timeline, player: Player) {
	let routines = $state.raw<Routine[]>([]);
	$effect(() => {
		const { id, clock } = story();
		void clock.effectiveClockAtMs;
		let live = true;
		app.commands.storyRoutinesAtV1(id, null).then(
			found => live && (routines = found),
			() => {}, // The places are still there without the people.
		);
		return () => (live = false);
	});
	const spots = $derived(spotsOf(player.game, routines, [timeline.place ?? "", ...timeline.events.flatMap(e => (e.channel === "scene" ? (e.place ?? []) : []))], id => (app.castOf(story().id).includes(id) ? app.person(id) : undefined)));
	return {
		get spots() {
			return spots;
		},
		/** Goes there without meeting anyone new. What is said next happens there. */
		go(place: string) {
			timeline.place = place;
			player.preview = null;
			player.toEnd();
		},
		/** Meets some of the people there. Only they are part of the scene from then on. */
		async meet(place: string, who: string[]): Promise<boolean> {
			const { id } = story();
			const cast = app.castOf(id);
			const here = app.hereOf(id);
			const same = here.length === who.length && here.every(p => who.includes(p));
			try {
				if (!same && cast.length > 1) {
					const { expectedVisibilityEpoch, expectedRestoreGeneration } = app.fence();
					const names = who.map(p => app.person(p)?.name ?? "").join(", ");
					await app.commands.sceneAbsentSetV1(id, cast.filter(p => !who.includes(p)), t("game.meetLine", { place, names }), expectedVisibilityEpoch, expectedRestoreGeneration);
					await app.readAbsent(id);
					app.touch();
				}
				this.go(place);
				return true;
			} catch (error) {
				showError(t("error.save"), error);
				return false;
			}
		},
	};
}
