import { SvelteSet } from "svelte/reactivity";
import type { StoryRecordV1_Serialize as Story } from "$/lib/bindings";
import { t } from "$/i18n/index.svelte";
import { showError } from "$/ui/notices.svelte";
import { parse } from "./people";
import type { AppState } from "./state.svelte";

/** A message the person wrote for later. It has not happened yet, so it is no event and waits in the story's `metaJson`. */
export interface Later {
	/** Also the id of the request, so that sending twice says it once. */
	id: string;
	/** A branch copies what waits. Only the story it was written in sends it. */
	story: string;
	channel: string;
	to: string[];
	body: string;
	attachments: string[];
	/** Real time. */
	at: number;
	reply: boolean;
	/** It was tried and did not go out. It is not tried again by itself. */
	failed?: boolean;
}
const EVERY = 15_000;
export const laterOf = (story: Pick<Story, "id" | "metaJson">): Later[] => {
	const { later } = parse(story.metaJson);
	return Array.isArray(later) ? (later as Later[]).filter(l => l?.story === story.id && typeof l.body === "string" && Number.isFinite(l.at)) : [];
};

export interface Sender {
	add: (one: Omit<Later, "id">) => Promise<void>;
	remove: (one: Later) => Promise<void>;
	send: (one: Later) => Promise<void>;
	look: () => Promise<void>;
	sending: (one: Later) => boolean;
	destroy: () => void;
}
export function createLater(app: () => AppState): Sender {
	const sending = new SvelteSet<string>();
	const put = (story: string, change: (all: Later[]) => Later[]) => {
		const known = app().story(story);
		const next = known ? change(laterOf(known)) : [];
		return app().patchStoryMeta(story, { later: next.length ? next : undefined });
	};
	const remove = (one: Later) => put(one.story, all => all.filter(l => l.id !== one.id));
	const busy = (one: Later) => app().tasks.snapshot?.tasks.some(task => task.scopeKey === `story:${one.story}:${one.channel}` && (task.status === "pending" || task.status === "running")) ?? false;

	async function send(one: Later) {
		const here = app();
		const persona = here.story(one.story)?.personaId;
		if (!persona || sending.has(one.id) || busy(one)) return;
		sending.add(one.id);
		const audienceIds = [persona, ...one.to];
		try {
			if (one.reply) {
				const request = here.generationRequest(one.story);
				if (!request) throw new Error(t("story.noProvider"));
				await here.commands.generateStartV1({ ...request, requestId: one.id, channel: one.channel, speakerIds: one.to, audienceIds, groupSecretFilter: one.to.length > 1, narrator: null, userMessageBody: one.body, userActorId: persona, attachments: one.attachments });
				await here.tasks.resync();
			} else await here.commands.storyAppendEventV1({ storyId: one.story, uid: `later:${one.id}`, channel: one.channel, kind: "user", actorId: persona, audienceIds, body: one.body, metaJson: one.attachments.length ? JSON.stringify({ attachments: one.attachments }) : null });
			await remove(one);
			here.touch();
		} catch (error) {
			await put(one.story, all => all.map(l => (l.id === one.id ? { ...l, failed: true } : l)));
			showError(t("later.failed"), error);
		} finally {
			sending.delete(one.id);
		}
	}
	let looking = false;
	async function look() {
		if (looking) return;
		looking = true;
		const due = app()
			.everyStory.flatMap(laterOf)
			.filter(l => !l.failed && l.at <= Date.now())
			.toSorted((a, b) => a.at - b.at);
		for (const one of due) await send(one);
		looking = false;
	}
	const timer = setInterval(() => void look(), EVERY);
	return {
		add: (one: Omit<Later, "id">) => put(one.story, all => [...all, { ...one, id: crypto.randomUUID() }]),
		remove,
		send,
		look,
		sending: (one: Later) => sending.has(one.id),
		destroy: () => clearInterval(timer),
	};
}
