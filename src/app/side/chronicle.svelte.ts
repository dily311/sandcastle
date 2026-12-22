import { untrack } from "svelte";
import type { ChapterMarkerV1 as Chapter, EventRecordV1_Serialize as StoryEvent, StoryRecordV1_Serialize as Story } from "$/lib/bindings";
import { t } from "$/i18n/index.svelte";
import { showError } from "$/ui/notices.svelte";
import { everything } from "../exporting";
import { isSeen } from "../people";
import type { AppState } from "../state.svelte";
import { sectionsOf } from "./moments";

/** The whole story as the reader knows it, for the panels that look over all of it. Follows what is written. */
export function createChronicle(app: AppState, story: () => Story) {
	let events = $state.raw<StoryEvent[]>([]);
	let chapters = $state.raw<Chapter[]>([]);
	let loaded = $state(false);
	let asked = 0;
	const sections = $derived(sectionsOf(events, chapters));

	const stamp = $derived(`${app.changes}:${story().updatedAtMs}`);
	$effect(() => {
		void stamp;
		untrack(() => void load());
	});
	async function load() {
		const mine = ++asked;
		const { id, personaId } = story();
		try {
			const [all, marks] = await Promise.all([everything(app.commands, id), app.commands.chapterListV1(id, [])]);
			if (mine !== asked) return;
			events = all.filter(e => isSeen(e, personaId));
			chapters = marks;
			loaded = true;
		} catch (error) {
			if (mine === asked) showError(t("error.load"), error);
		}
	}
	return {
		get events() {
			return events;
		},
		get sections() {
			return sections;
		},
		get moments() {
			return sections.flatMap(s => s.moments);
		},
		get loaded() {
			return loaded;
		},
	};
}
