import { t } from "$/i18n/index.svelte";
import { showError } from "$/ui/notices.svelte";
import type { AppState } from "./state.svelte";

/** First messages and the weeks behind them. The engine looks by itself now and then, and only while the person allows it. */
export function createOutreach(app: () => Pick<AppState, "commands" | "touch" | "reread" | "generation" | "fence">) {
	/** Whose week is being written. */
	let writing = $state<string | null>(null);
	/** The story whose people are given a week. */
	let looking = $state<string | null>(null);
	return {
		get writing() {
			return writing;
		},
		get looking() {
			return looking;
		},
		async writeWeek(story: string, person: string) {
			const here = app();
			const choice = here.generation(story);
			if (writing || !choice) return;
			writing = person;
			try {
				const seen = here.fence();
				await here.commands.routineGenerateV1(story, person, choice.profile.id, choice.model, seen.expectedVisibilityEpoch, seen.expectedRestoreGeneration);
				here.touch();
			} catch (error) {
				showError(t("error.routine"), error);
			} finally {
				writing = null;
			}
		},
		/** Right after it was allowed, instead of at the next look. */
		async look(story: string) {
			if (looking === story) return;
			looking = story;
			try {
				const { expectedVisibilityEpoch, expectedRestoreGeneration } = app().fence();
				await app().commands.outreachLookV1(story, expectedVisibilityEpoch, expectedRestoreGeneration);
				await app().reread(story);
			} catch (error) {
				showError(t("error.routine"), error);
			} finally {
				looking = null;
				app().touch();
			}
		},
	};
}
