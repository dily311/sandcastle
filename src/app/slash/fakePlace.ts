import { vi, type Mock } from "vitest";
import type { EventRecordV1_Serialize as StoryEvent, StoryVariableV1_Serialize as Variable } from "$/lib/bindings";
import type { AppState } from "$/app/state.svelte";
import { createUnsent, draftKey } from "$/app/unsent.svelte";
import type { Timeline } from "$/pages/story/timeline.svelte";
import type { Place } from "./commands";

export interface FakePlaceResult {
	place: Place;
	app: {
		commands: {
			storyVariablesV1: Mock;
			storyVariablesSetV1: Mock;
			storyAppendEventV1: Mock;
			sendUserMessageV1: Mock;
			asideGenerateV1: Mock;
		};
		readonly personaEpoch: number;
		fence: () => { expectedVisibilityEpoch: string; expectedRestoreGeneration: string };
		sealed: () => { expectedVisibilityEpoch: string; expectedRestoreGeneration: string };
		story: () => { id: string; personaId: string; clock: { effectiveClockAtMs: string; driver: string } };
		castOf: () => string[];
		person: (id: string | null) => { id: string; name: string; kind: string } | undefined;
		people: { id: string; name: string; kind: string }[];
		generation: () => { profile: { id: string }; model: string };
		touch: Mock;
		unsent: ReturnType<typeof createUnsent>;
		library: { all: Mock; get: Mock; binding: Mock; bind: Mock; save: Mock };
		setPersona: Mock;
		setGeneration: Mock;
		setClock: Mock;
		split: Mock;
		readerOf: () => string;
		search: Mock;
		marks: { add: Mock };
	};
	commands: FakePlaceResult["app"]["commands"];
	timeline: {
		channel: string;
		events: StoryEvent[];
		others: string[];
		writing: boolean;
		lastReply: StoryEvent | null;
		mine: (e: StoryEvent) => boolean;
		refresh: Mock;
		send: Mock;
		act: Mock;
		remove: Mock;
		stop: Mock;
	};
	unsent: ReturnType<typeof createUnsent>;
	field: string;
	bump: () => void;
}

/** A story with one persona and one character, and the calls a slash run may make, for tests. */
export function fakePlace({ channel = "scene", variables = [] as Partial<Variable>[], events = [] as Partial<StoryEvent>[] } = {}): FakePlaceResult {
	let personaEpoch = 0;
	let persona = "me";
	const unsent = createUnsent();
	const event = (e: Partial<StoryEvent>, i: number): StoryEvent => ({ storyId: "s", ownerStoryId: "s", seq: String(i + 1), uid: `e${i}`, originUid: null, atMs: "0", realAtMs: "0", channel: "scene", kind: "assistant", actorId: "yuna", actorName: "Yuna", place: null, body: "", audienceIds: ["me", "yuna"], metaJson: "{}", deleted: false, purged: false, rev: "1", ...e });
	const list = events.map(event);
	const commands = {
		storyVariablesV1: vi.fn(async () => ({ variables: variables.map(v => ({ key: "", valueJson: '""', defined: false, changedSeq: null, tainted: false, varScope: "story_public", ...v })), panels: [] })),
		storyVariablesSetV1: vi.fn(async () => ({ variables: [], panels: [] })),
		storyAppendEventV1: vi.fn(async () => list[0]),
		sendUserMessageV1: vi.fn(async () => list[0]),
		asideGenerateV1: vi.fn(async () => "/setvar key=owned 1"),
	};
	const people = [
		{ id: "me", name: "Me", kind: "persona" },
		{ id: "other", name: "Other", kind: "persona" },
		{ id: "yuna", name: "Yuna", kind: "character" },
	];
	const library = { all: vi.fn(() => []), get: vi.fn(), binding: vi.fn(), bind: vi.fn(), save: vi.fn() };
	const app = {
		commands,
		get personaEpoch() {
			return personaEpoch;
		},
		fence: () => ({ expectedVisibilityEpoch: "7", expectedRestoreGeneration: "1" }),
		sealed: () => ({ expectedVisibilityEpoch: "7", expectedRestoreGeneration: "1" }),
		story: () => ({ id: "s", personaId: persona, clock: { effectiveClockAtMs: "0", driver: "narrative" } }),
		castOf: () => ["yuna"],
		person: (id: string | null) => people.find(p => p.id === id),
		people,
		generation: () => ({ profile: { id: "p" }, model: "m" }),
		touch: vi.fn(),
		unsent,
		library,
		setPersona: vi.fn(async (_: string, id: string) => {
			personaEpoch++;
			persona = id;
		}),
		setGeneration: vi.fn(),
		setClock: vi.fn(),
		split: vi.fn(),
		readerOf: () => persona,
		search: vi.fn(),
		marks: { add: vi.fn() },
	};
	const timeline = {
		channel,
		events: list,
		others: ["yuna"],
		writing: false,
		lastReply: list.at(-1) ?? null,
		mine: (e: StoryEvent) => e.kind === "user",
		refresh: vi.fn(async () => {}),
		send: vi.fn(async () => true),
		act: vi.fn(async () => {}),
		remove: vi.fn(async () => {}),
		stop: vi.fn(async () => {}),
	};
	const field = draftKey({ storyId: "s", channel, personaId: "me", audience: channel === "scene" ? [] : ["yuna"], restoreGeneration: "1" });
	const place: Place = { app: app as unknown as AppState, storyId: "s", channel, timeline: timeline as unknown as Timeline, field: () => field };
	return { place, app, commands, timeline, unsent, field, bump: () => void personaEpoch++ };
}
