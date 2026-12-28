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
	/** Words that were not typed as a command, and go out as they are. */
	literalDraft?: boolean;
	/** Set by the engine: the device that wrote it. Only that one sends it, so it is not paid for twice. */
	ownerDeviceId?: string | null;
	/** Set by the engine for messages from before it knew who wrote them. They can be read and taken back, not sent. */
	legacyQuarantined?: boolean;
	personaId?: string;
}
const EVERY = 15_000;
export const laterOf = (story: Pick<Story, "id" | "metaJson">): Later[] => {
	const { later } = parse(story.metaJson);
	return Array.isArray(later) ? (later as Later[]).filter(l => l?.story === story.id && typeof l.body === "string" && Number.isFinite(l.at)) : [];
};

/** Whether this device may send it, by itself or when asked. Another device, or an old message, may only be read and taken back. */
export const ownedHere = (one: Later, deviceId: string | null) => one.legacyQuarantined !== true && (one.ownerDeviceId ?? null) === deviceId;

export interface Sender {
	add: (one: Omit<Later, "id" | "ownerDeviceId" | "legacyQuarantined" | "personaId">) => Promise<void>;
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
		if (!persona || sending.has(one.id) || busy(one) || !ownedHere(one, here.deviceId) || (one.personaId && one.personaId !== persona)) return;
		sending.add(one.id);
		const audienceIds = [persona, ...one.to];
		const since = here.personaEpoch;
		try {
			const seen = here.sealed();
			if (one.reply) {
				const request = here.generationRequest(one.story);
				if (!request) throw new Error(t("story.noProvider"));
				await here.commands.generateStartV1({ ...request, requestId: one.id, channel: one.channel, speakerIds: one.to, audienceIds, groupSecretFilter: one.to.length > 1, narrator: null, userMessageBody: one.body, userMessageLiteral: one.literalDraft === true, userActorId: persona, attachments: one.attachments, ...seen });
				await here.tasks.resync();
			} else await here.commands.sendUserMessageV1({ storyId: one.story, channel: one.channel, kind: "user", actorId: persona, audienceIds, body: one.body, literalDraft: one.literalDraft === true, attachments: one.attachments, ...seen });
			if (since !== here.personaEpoch) return;
			await remove(one);
			here.touch();
		} catch (error) {
			if (since !== here.personaEpoch) return;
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
		const here = app();
		const due = here.everyStory
			.flatMap(laterOf)
			.filter(l => !l.failed && l.at <= Date.now() && ownedHere(l, here.deviceId))
			.toSorted((a, b) => a.at - b.at);
		for (const one of due) await send(one);
		looking = false;
	}
	const timer = setInterval(() => void look(), EVERY);
	return {
		add: one => put(one.story, all => [...all, { ...one, id: crypto.randomUUID() }]),
		remove,
		send,
		look,
		sending: (one: Later) => sending.has(one.id),
		destroy: () => clearInterval(timer),
	};
}
