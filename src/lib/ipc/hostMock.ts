import type { HostMemberV1_Serialize as Member, HostV1_Serialize as Host, IpcErrorV1, PersonRecordV1_Serialize as Person, commands } from "$/lib/bindings";

type HostCommands = Pick<typeof commands, "hostGetV1" | "hostCastUpsertV1" | "hostCastReorderV1" | "hostCastRemoveV1" | "hostCastCopyV1" | "hostCastFromLorebookV1" | "storyStartV1" | "sceneAbsentGetV1" | "sceneAbsentSetV1">;
type Others = Omit<typeof commands, keyof HostCommands>;
interface Tie {
	id: string;
	order: number;
	always: boolean;
	keys: string[];
	aliases: string[];
}

const invalid: IpcErrorV1 = { code: "VALIDATION_ERROR", message: "invalid", retryable: false };
const metaOf = (record: { metaJson: string }): Record<string, unknown> => JSON.parse(record.metaJson || "{}");
const tieOf = (person: Person) => metaOf(person).host as Tie | undefined;

/** Built from the other commands, as the engine keeps all of it in people, stories, and events. */
export function createHostMockHandlers(engine: () => Others): HostCommands {
	const members = async (host: string) => {
		const people = await engine().storyListPeopleV1(false);
		return people.filter(p => tieOf(p)?.id === host).sort((a, b) => tieOf(a)!.order - tieOf(b)!.order);
	};
	const read = async (personId: string): Promise<Host> => {
		const person = (await engine().storyListPeopleV1(false)).find(p => p.id === personId);
		if (!person) throw { code: "PERSON_NOT_FOUND", message: "not found", retryable: false } satisfies IpcErrorV1;
		const own = (await engine().libraryListV1(null, false)).filter(i => i.scopeId === personId);
		const count = (kind: string) => own.filter(i => i.kind === kind).length;
		const cast = (await members(personId)).map((person): Member => {
			const { always, keys, aliases } = tieOf(person)!;
			return { person, always, keys, aliases };
		});
		return { personId, cast, lorebooks: count("lorebook"), regexes: count("regex"), statusPanels: count("status_panel"), presetId: (metaOf(person).presetId as string | undefined) ?? null };
	};
	const tieUp = (person: Person, host: Tie | undefined) => engine().storyUpdatePersonV1({ id: person.id, metaJson: JSON.stringify({ ...metaOf(person), host }) });
	async function join(host: string, personId: string) {
		for (const story of await engine().storyListV1(true)) {
			const { hostId, castOff } = metaOf(story) as { hostId?: string; castOff?: string[] };
			if (hostId === host && !castOff?.includes(personId)) await engine().storyAddCastMemberV1(story.id, personId);
		}
	}
	async function make(host: string, name: string, tie: Omit<Tie, "id" | "order">, cardJson: string | null) {
		const order = ((await members(host)).map(p => tieOf(p)!.order).at(-1) ?? -1) + 1;
		const person = await engine().storyCreatePersonV1({ kind: "cast", name, cardJson, metaJson: JSON.stringify({ host: { id: host, order, ...tie } }) });
		await join(host, person.id);
		return person;
	}
	return {
		hostGetV1: read,
		hostCastUpsertV1: async ({ hostId, personId, name, cardJson, always, keys, aliases }) => {
			if (!personId) await make(hostId, name, { always, keys, aliases }, cardJson ?? null);
			else {
				const person = (await members(hostId)).find(p => p.id === personId);
				if (!person) throw invalid;
				await engine().storyUpdatePersonV1({ id: personId, name, cardJson, metaJson: JSON.stringify({ ...metaOf(person), host: { ...tieOf(person)!, always, keys, aliases } }) });
			}
			return read(hostId);
		},
		hostCastReorderV1: async (hostId, ids) => {
			for (const person of await members(hostId)) await tieUp(person, { ...tieOf(person)!, order: ids.indexOf(person.id) });
			return read(hostId);
		},
		hostCastRemoveV1: async (hostId, personId) => {
			const person = (await members(hostId)).find(p => p.id === personId);
			if (!person) throw invalid;
			await tieUp(person, undefined);
			return read(hostId);
		},
		hostCastCopyV1: async (ids, to) => {
			const people = await engine().storyListPeopleV1(false);
			const made: Person[] = [];
			for (const id of ids) {
				const person = people.find(p => p.id === id);
				if (!person) throw invalid;
				made.push(to ? await make(to, person.name, { always: true, keys: [], aliases: [] }, person.cardJson) : await engine().storyCreatePersonV1({ kind: "character", name: person.name, cardJson: person.cardJson }));
			}
			return made;
		},
		hostCastFromLorebookV1: async ({ hostId, lorebookId, entryIds, original }) => {
			const item = (await engine().libraryListV1("lorebook", false)).find(i => i.id === lorebookId);
			if (!item) throw invalid;
			const book = JSON.parse(item.dataJson) as { entries: Record<string, { uid?: string | number; comment?: string; keys?: string[]; key?: string[]; content: string; constant?: boolean; enabled?: boolean }> };
			const taken = Object.entries(book.entries).filter(([at, e]) => entryIds.includes(String(e.uid ?? at)));
			for (const [at, e] of taken) {
				const keys = e.keys ?? e.key ?? [];
				await make(hostId, e.comment || keys[0], { always: e.constant === true, keys, aliases: [] }, JSON.stringify({ description: e.content }));
				if (original === "delete") delete book.entries[at];
				if (original === "disable") e.enabled = false;
			}
			await engine().libraryUpsertV1({ ...item, dataJson: JSON.stringify(Array.isArray(book.entries) ? { ...book, entries: Object.values(book.entries) } : book) });
			return read(hostId);
		},
		storyStartV1: async input => {
			const all = engine();
			const source = input.from.kind === "story" ? input.from.id : null;
			const from = (await all.storyListV1(true)).find(s => s.id === source);
			const host = input.from.kind === "host" ? input.from.id : null;
			const everyone = input.from.kind === "people" ? input.from.ids : host ? (await members(host)).map(p => p.id) : (await all.storyListCastV1(source!)).filter(c => c.kind !== "persona").map(c => c.personId);
			if (host && !everyone.length) throw invalid;
			const cast = input.castIds ?? everyone;
			const names = (await all.storyListPeopleV1(false)).filter(p => p.id === host || (!host && cast.includes(p.id))).map(p => p.name);
			const old = from ? metaOf(from) : {};
			const setup = Object.fromEntries(["hostId", "castOrder", "narrator", "generation", "look", "theme"].filter(k => k in old).map(k => [k, old[k]]));
			const meta = { ...setup, ...(host && { hostId: host }), ...JSON.parse(input.metaJson ?? "{}") };
			const personaId = input.personaId ?? from?.personaId ?? null;
			const story = { title: input.title || from?.title || names.join(", "), personaId, clockDriver: "narrative" as const, initialClockAtMs: String(Date.now()), metaJson: JSON.stringify(meta) };
			const [greetingBody, ...alternateGreetings] = input.openings;
			const audienceIds = [...(personaId ? [personaId] : []), ...cast];
			const made = greetingBody ? (await all.storyCreateWithGreetingV1({ story, characterId: input.openerId ?? cast[0], audienceIds, greetingBody, alternateGreetings })).story : await all.storyCreateV1(story);
			for (const person of cast) await all.storyAddCastMemberV1(made.id, person);
			if (input.writesFirst) {
				const { updatedAtMs: _, failing: __, ...policy } = await all.scheduleGetProactivePolicyV1(made.id);
				await all.scheduleSetProactivePolicyV1({ ...policy, enabled: true });
			}
			return made;
		},
		sceneAbsentGetV1: async storyId => {
			const { events } = await engine().storyTimelinePageV1({ storyId, channel: "scene", limit: 500 });
			const last = events.filter(e => e.kind === "presence" && !e.deleted).at(-1);
			return last ? (metaOf(last).absentIds as string[]) : [];
		},
		sceneAbsentSetV1: async (storyId, absentIds, body) => {
			const cast = (await engine().storyListCastV1(storyId)).map(c => c.personId);
			return engine().storyAppendEventV1({ storyId, channel: "scene", kind: "presence", actorId: null, audienceIds: cast, body, metaJson: JSON.stringify({ absentIds }) });
		},
	};
}
