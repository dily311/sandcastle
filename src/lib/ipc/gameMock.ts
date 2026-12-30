import type { commands, IpcErrorV1 } from "$/lib/bindings";

type GameCommands = Pick<typeof commands, "storyStageSetV1" | "storyRoutinesAtV1" | "storyGiveItemV1" | "storyGameStateV1" | "stageDirectV1">;
const invalid: IpcErrorV1 = { code: "VALIDATION_ERROR", message: "Invalid", retryable: false };
const parse = (json: string) => JSON.parse(json) as Record<string, any>;

/** What a game asks of the engine, over the same stories, values, and routines as the rest of the mock. */
export function createGameMockHandlers(engine: () => typeof commands, setMeta: (storyId: string, seq: string, metaJson: string) => void): GameCommands {
	return {
		storyStageSetV1: async ({ storyId, seq, stageJson }) => {
			const read = async () => (await engine().storyTimelinePageV1({ storyId, limit: 500 })).events.find(e => e.seq === seq);
			const event = await read();
			if (!event) throw invalid;
			const { stage: _, ...meta } = parse(event.metaJson);
			setMeta(storyId, seq, JSON.stringify(stageJson ? { ...meta, stage: parse(stageJson) } : meta));
			return (await read())!;
		},
		/** Only endings with one number to reach, as the values are now. */
		storyGameStateV1: async storyId => {
			const all = engine();
			const story = (await all.storyListV1(false)).find(s => s.id === storyId);
			const game = parse(story?.metaJson ?? "{}").game ?? {};
			const { variables } = await all.storyVariablesV1(storyId, null, "scene");
			const met = (when: { variable: string; op: string; value: number }[]) => when.every(c => { const now = Number(JSON.parse(variables.find(v => v.key === c.variable)?.valueJson ?? "0")); return c.op === ">=" ? now >= c.value : now <= c.value; });
			const last = (await all.storyTimelinePageV1({ storyId, channel: "scene", limit: 1 })).events.at(-1);
			const ending = (game.endings ?? []).find((e: any) => e.when.length && met(e.when));
			return { place: last?.place ?? null, sceneId: (game.scenes ?? []).find((x: any) => met(x.when))?.id ?? null, endings: ending && last ? [{ id: ending.id, seq: last.seq }] : [] };
		},
		stageDirectV1: async ({ storyId, entries }) => {
			const people = (await engine().storyListCastV1(storyId)).filter(c => c.kind !== "persona");
			return { entries: entries.map(e => ({ seq: e.seq, cues: [{ line: 0, background: null, people: people.slice(0, 1).map(p => ({ personId: p.personId, name: p.name, expression: "joy", position: "left" })), cut: false }] })), missing: ["밤바다"] };
		},
		storyRoutinesAtV1: async (storyId, atMs) => {
			const all = engine();
			const story = (await all.storyListV1(false)).find(s => s.id === storyId);
			const at = new Date(Number(atMs ?? story?.clock.effectiveClockAtMs ?? 0));
			const minute = at.getHours() * 60 + at.getMinutes();
			const now = (await all.scheduleListRoutinesV1(storyId, null)).filter(r => r.weekdayMask & (1 << ((at.getDay() + 6) % 7)) && r.startMinute <= minute && minute < r.endMinute);
			return [...new Map(now.map(r => [r.personId, r])).values()].map(({ personId, status, place, label }) => ({ personId, status, place, label }));
		},
		storyGiveItemV1: async input => {
			const all = engine();
			const { events } = await all.storyTimelinePageV1({ storyId: input.storyId, limit: 500 });
			const done = events.find(e => parse(e.metaJson).gameAction?.logicalActionId === input.logicalActionId);
			if (done) return { eventSeq: done.seq, alreadyGiven: true };
			const held = (await all.storyVariablesV1(input.storyId, null, "scene")).variables.find(v => v.key === input.itemKey);
			const items: string[] = JSON.parse(JSON.parse(held?.valueJson ?? '"[]"') as string);
			const at = items.indexOf(input.item);
			if (at < 0) throw { ...invalid, code: "ITEM_NOT_HELD" };
			items.splice(at, 1);
			await all.storyVariablesSetV1(input.storyId, [{ key: input.itemKey, valueJson: JSON.stringify(JSON.stringify(items)) }], "scene", null, null, null);
			const actorId = (await all.storyListV1(false)).find(s => s.id === input.storyId)?.personaId ?? null;
			const event = await all.storyAppendEventV1({ storyId: input.storyId, channel: "scene", kind: "user", actorId, audienceIds: input.audienceIds, body: input.body, place: input.place ?? null, metaJson: JSON.stringify({ gameAction: { logicalActionId: input.logicalActionId } }) });
			return { eventSeq: event.seq, alreadyGiven: false };
		},
	};
}
