import type { IpcErrorV1, commands } from "$/lib/bindings";

type PhoneCommands = Pick<typeof commands, "phoneOwnersV1" | "phoneProfileGenerateV1" | "phoneFeedRefreshV1" | "threadClearV1" | "threadExportV1" | "outreachLookV1">;
type Others = Omit<typeof commands, keyof PhoneCommands>;

const parse = (json: string): Record<string, unknown> => JSON.parse(json || "{}");
const missing: IpcErrorV1 = { code: "THREAD_NOT_FOUND", message: "not found", retryable: false };

/** Built from the other commands, as the engine keeps all of it in people, stories, and events. */
export function createPhoneMockHandlers(engine: () => Others, emptied: Set<string>): PhoneCommands {
	const said = async (storyId: string, channel: string) => (await engine().storyTimelinePageV1({ storyId, channel, limit: 500 })).events;
	return {
		phoneOwnersV1: async () => {
			const stories = await engine().storyListV1(false);
			const personas = (await engine().storyListPeopleV1(false)).filter(p => p.kind === "persona");
			return Promise.all(
				personas.map(async ({ id }) => {
					const story = stories.find(s => s.personaId === id && parse(s.metaJson).daily === true);
					if (!story) return { personaId: id, storyId: null, contacts: 0, rooms: 0, messages: 0, pictureBytes: "0" };
					const { hidden = [] } = (parse(story.metaJson).contacts ?? {}) as { hidden?: string[] };
					const cast = (await engine().storyListCastV1(story.id)).filter(c => c.kind !== "persona" && !hidden.includes(c.personId));
					const { events } = await engine().storyTimelinePageV1({ storyId: story.id, limit: 500 });
					const talks = events.filter(e => /^(dm|group):/.test(e.channel));
					return { personaId: id, storyId: story.id, contacts: cast.length, rooms: new Set(talks.map(e => e.channel)).size, messages: talks.length, pictureBytes: "0" };
				}),
			);
		},
		phoneProfileGenerateV1: async () => ({ status: "비 오는 날이 좋아", note: "우산은 하나면 돼", songTitle: "Rain", songArtist: null }),
		phoneFeedRefreshV1: async storyId => {
			const story = (await engine().storyListV1(false)).find(s => s.id === storyId);
			if (!story?.personaId) return { posts: 0, comments: 0, reactions: 0 };
			const meta = parse(story.metaJson);
			const hidden = meta.daily === true ? ((meta.contacts as { hidden?: string[] } | undefined)?.hidden ?? []) : [];
			const cast = (await engine().storyListCastV1(storyId)).filter(c => c.kind !== "persona" && !hidden.includes(c.personId));
			if (!cast.length) return { posts: 0, comments: 0, reactions: 0 };
			const audienceIds = [story.personaId, ...cast.map(c => c.personId)];
			const existing = await engine().surfaceSnsListFeedV1({ storyId, channel: "feed", viewerIds: [story.personaId], limit: 20 });
			const first = cast[0];
			await engine().surfaceSnsPostV1({ storyId, channel: "feed", actorId: first.personId, audienceIds, body: "오늘 바람이 참 좋다" });
			let comments = 0;
			let reactions = 0;
			const target = existing.find(p => p.event.actorId !== first.personId) ?? existing[0];
			if (target) {
				const commenter = cast.find(c => c.personId !== target.event.actorId) ?? first;
				await engine().surfaceSnsCommentV1({ storyId, channel: "feed", parentEventSeq: target.event.seq, actorId: commenter.personId, audienceIds, body: "나도 그렇게 생각해!" });
				comments = 1;
				const liked = target.reactions.find(r => r.reaction === "like")?.actorIds ?? [];
				if (!liked.includes(commenter.personId)) {
					await engine().surfaceSnsReactV1({ storyId, postSeq: target.event.seq, actorId: commenter.personId, reaction: "like" });
					reactions = 1;
				}
			}
			return { posts: 1, comments, reactions };
		},
		threadClearV1: async (storyId, channels) => {
			let cleared = 0;
			for (const channel of channels) {
				for (const { seq } of await said(storyId, channel)) {
					await engine().storyMutateEventV1({ storyId, seq, mutation: { op: "softDelete" } });
					cleared++;
				}
				const story = (await engine().storyListV1(false)).find(s => s.id === storyId)!;
				const room = (await engine().surfaceListThreadsV1(storyId, story.personaId!)).find(x => x.channel === channel);
				if (room) emptied.add(room.id);
				const { rooms, later, ...meta } = parse(story.metaJson) as { rooms?: Record<string, unknown>; later?: { channel: string }[] };
				const { [channel]: _, ...others } = rooms ?? {};
				await engine().storyUpdateV1({ id: storyId, metaJson: JSON.stringify({ ...meta, ...(rooms && { rooms: others }), ...(later && { later: later.filter(l => l.channel !== channel) }) }) });
			}
			return cleared;
		},
		outreachLookV1: async () => null,
		threadExportV1: async (storyId, channel, format) => {
			const events = await said(storyId, channel);
			if (!events.length) throw missing;
			const text = events.map(e => `${e.actorName ?? ""}: ${e.body}`).join("\n");
			const bytes = new TextEncoder().encode(text);
			return { fileName: `room.${format}`, mimeType: "text/plain", payloadBase64: btoa(String.fromCharCode(...bytes)), sizeBytes: bytes.length };
		},
	};
}
