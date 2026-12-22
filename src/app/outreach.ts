import type { ProactivePolicyV1 as Policy } from "$/lib/bindings";
import type { AppState } from "./state.svelte";

const EVERY = 10 * 60_000;

/** Now and then asks the engine whether someone in the last story wants to write first. The engine decides, and pays, only while the person allows it. */
export function createOutreach(app: () => Pick<AppState, "commands" | "lastStory" | "story" | "castOf" | "generation">) {
	let asking = false;
	async function look() {
		const here = app();
		const { commands } = here;
		const now = here.lastStory ? here.story(here.lastStory) : undefined;
		const choice = now && here.generation(now.id);
		if (asking || !now?.personaId || !choice) return;
		asking = true;
		try {
			const policy: Policy = await commands.scheduleGetProactivePolicyV1(now.id);
			if (!policy.enabled) return;
			for (const actorId of here.castOf(now.id)) {
				const participantIds = [now.personaId, actorId];
				const known = (await commands.surfaceListThreadsV1(now.id, now.personaId)).find(x => x.surfaceKind === "dm" && x.participantIds.includes(actorId));
				// Only those who already exchanged numbers.
				if (!known) continue;
				const { decision } = await commands.scheduleEvaluateAndEnqueueV1({ storyId: now.id, mode: "evaluate_proactive", channel: known.channel, actorId, audienceIds: participantIds, profileId: choice.profile.id, modelOverride: choice.model, kind: "proactive_dm" });
				if (decision === "allowed_scheduled") break;
			}
		} catch {
			// It was not asked for, so its failure is nobody's concern. The task list keeps what went wrong.
		} finally {
			asking = false;
		}
	}
	const timer = setInterval(() => void look(), EVERY);
	return { look: () => void look(), destroy: () => clearInterval(timer) };
}
