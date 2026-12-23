import type { ProactivePolicyV1 as Policy, StoryRecordV1_Serialize as Story } from "$/lib/bindings";
import { t } from "$/i18n/index.svelte";
import { showError } from "$/ui/notices.svelte";
import { parse } from "./people";
import type { AppState } from "./state.svelte";

const EVERY = 10 * 60_000;

/** Now and then asks the engine whether someone in the last story, or on the own phone, wants to write first. The engine decides, and pays, only while the person allows it. */
export function createOutreach(app: () => Pick<AppState, "commands" | "touch" | "patchStoryMeta" | "lastStory" | "story" | "contactsOf" | "generation" | "phoneHolder" | "dailyOf">) {
	let asking = false;
	/** Whose week is being written. */
	let writing = $state<string | null>(null);
	async function look() {
		const here = app();
		if (asking) return;
		asking = true;
		for (const story of [here.lastStory ? here.story(here.lastStory) : undefined, here.dailyOf(here.phoneHolder?.id)]) if (story) await ask(story);
		asking = false;
	}
	async function ask(now: Story) {
		const here = app();
		const { commands } = here;
		const choice = here.generation(now.id);
		if (!now.personaId || !choice) return;
		try {
			const policy: Policy = await commands.scheduleGetProactivePolicyV1(now.id);
			if (!policy.enabled) return;
			await fillWeeks(now.id);
			for (const actorId of here.contactsOf(now.id)) {
				const participantIds = [now.personaId, actorId];
				const known = (await commands.surfaceListThreadsV1(now.id, now.personaId)).find(x => x.surfaceKind === "dm" && x.participantIds.includes(actorId));
				// Only those who already exchanged numbers.
				if (!known) continue;
				const { decision } = await commands.scheduleEvaluateAndEnqueueV1({ storyId: now.id, mode: "evaluate_proactive", channel: known.channel, actorId, audienceIds: participantIds, profileId: choice.profile.id, modelOverride: choice.model, kind: "proactive_dm" });
				if (decision === "allowed_scheduled") break;
			}
		} catch {
			// It was not asked for, so its failure is nobody's concern. The task list keeps what went wrong.
		}
	}
	/** Everyone gets a week once. Whoever was tried before is left alone, so that a failure is not paid for again and again. */
	async function fillWeeks(story: string) {
		const here = app();
		const tried = () => {
			const { routinesAsked } = parse(app().story(story)?.metaJson ?? "{}");
			return Array.isArray(routinesAsked) ? routinesAsked.map(String) : [];
		};
		const has = new Set((await here.commands.scheduleListRoutinesV1(story, null)).map(r => r.personId));
		for (const person of here.contactsOf(story)) {
			if (has.has(person) || tried().includes(person)) continue;
			await here.patchStoryMeta(story, { routinesAsked: [...tried(), person] });
			if (!(await writeWeek(story, person))) break;
		}
	}
	async function writeWeek(story: string, person: string) {
		const here = app();
		const choice = here.generation(story);
		if (writing || !choice) return false;
		writing = person;
		try {
			await here.commands.routineGenerateV1(story, person, choice.profile.id, choice.model);
			here.touch();
			return true;
		} catch (error) {
			showError(t("error.routine"), error);
			return false;
		} finally {
			writing = null;
		}
	}
	const timer = setInterval(() => void look(), EVERY);
	return {
		get writing() {
			return writing;
		},
		writeWeek,
		look: () => void look(),
		destroy: () => clearInterval(timer),
	};
}
