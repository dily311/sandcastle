import { SvelteMap } from "svelte/reactivity";
import type { LibraryItemV1_Serialize as Item } from "$/lib/bindings";
import { t } from "$/i18n/index.svelte";
import type { AppState } from "$/app/state.svelte";
import { memoriesOf } from "$/app/side/memories";

export interface Talk {
	own: boolean;
	text: string;
}
export function talksOf(item: Pick<Item, "dataJson"> | undefined): Talk[] {
	try {
		const { talks } = JSON.parse(item?.dataJson ?? "{}");
		return Array.isArray(talks) ? talks.filter((x): x is Talk => typeof x?.text === "string" && typeof x?.own === "boolean") : [];
	} catch {
		return [];
	}
}
const TALKS = 12_000;
const MEMORIES = 8_000;
/** The newest lines that fit. */
function last(lines: string[], most: number): string {
	const kept: string[] = [];
	let length = 0;
	for (const line of lines.toReversed()) {
		if ((length += line.length + 1) > most) break;
		kept.unshift(line);
	}
	return kept.join("\n");
}
export function requestOf(question: string, before: Talk[], memories: string[]): string {
	const talk = last(before.map(x => `${x.own ? "Writer" : "You"}: ${x.text}`), TALKS);
	return [memories.length ? `[Memories]\n${last(memories, MEMORIES)}` : "", talk ? `[Talk before this]\n${talk}` : "", `[Question]\n${question}`].filter(Boolean).join("\n\n");
}

/** What each talk waits for: its answer, or that somebody asks again. It goes on while another panel is open. */
const states = new SvelteMap<string, "waiting" | "failed">();
export const stateOf = (id: string | undefined) => (id ? states.get(id) : undefined);

async function memoriesFor(app: AppState, storyId: string): Promise<string[]> {
	const reader = app.readerOf(storyId);
	const [snapshot, summaries] = await Promise.all([
		app.commands.memoryListV1({ storyId, viewerIds: null, groupSecretFilter: false, includeInactive: false }),
		reader ? app.commands.memoryListSummariesV1(storyId, [reader], false) : null,
	]);
	const name = (id: string) => app.person(id)?.name ?? "";
	return memoriesOf(snapshot, reader && summaries ? [{ person: reader, snapshot, summaries }] : [])
		.filter(m => !m.hidden && !m.over)
		.toReversed()
		.map(m => `- ${m.kind === "character_belief" || m.kind === "character_memory" ? `(${name(m.who[0])}) ` : ""}${m.title ? `${m.title}: ` : ""}${m.text}`);
}
async function answer(app: AppState, storyId: string, id: string) {
	const choice = app.generation(storyId);
	const talks = talksOf(app.library.get(id));
	const question = talks.at(-1);
	if (!choice || !question?.own) return void states.delete(id);
	states.set(id, "waiting");
	try {
		const memories = await memoriesFor(app, storyId);
		const text = await app.commands.asideGenerateV1({ storyId, channel: "scene", request: requestOf(question.text, talks.slice(0, -1), memories), system: app.settings?.utilityPrompts.agent ?? null, withStory: true, profileId: choice.profile.id, modelOverride: choice.model, requestId: crypto.randomUUID(), ...app.fence() });
		const now = app.library.get(id);
		if (now) await app.library.save(now, { dataJson: JSON.stringify({ talks: [...talksOf(now), { own: false, text }] }) });
		states.delete(id);
	} catch {
		states.set(id, "failed");
	}
}
const NAME = 40;
/** Asks in a talk, or in a new one. Nothing is sent again by itself. */
export async function ask(app: AppState, storyId: string, id: string | undefined, text: string): Promise<string | undefined> {
	const talk = { own: true, text };
	const item = app.library.get(id);
	// Said before the question is kept, or it would look like one without an answer. A new talk has no id yet.
	const place = item?.id ?? storyId;
	states.set(place, "waiting");
	const saved = item
		? await app.library.save(item, { dataJson: JSON.stringify({ talks: [...talksOf(item), talk] }) })
		: await app.library.add("agent_chat", text.replace(/\s+/g, " ").slice(0, NAME) || t("agent.new"), { talks: [talk] }, "story", storyId);
	if (saved) void answer(app, storyId, saved.id);
	if (place !== saved?.id) states.delete(place);
	return saved?.id;
}
export const askAgain = (app: AppState, storyId: string, id: string) => (states.get(id) === "waiting" ? undefined : answer(app, storyId, id));
