import { stripTags } from "$/app/side/moments";
import type { commands, EventRecordV1_Serialize as StoryEvent, PageAskV1, StoryRecordV1_Serialize as Story } from "$/lib/bindings";

type PagesCommands = Pick<typeof commands, "peoplePageV1" | "libraryPageV1" | "storyPageV1" | "storyOutlineV1" | "storyPositionV1" | "storyPicturesV1" | "storyDeleteEventsV1">;
type Others = Omit<typeof commands, keyof PagesCommands>;
// biome-ignore lint/suspicious/noExplicitAny: what people wrote in their cards and stories
type Json = any;

const parse = (json: string): Json => JSON.parse(json || "{}");
const books = ["variables", "caught_up", "chapter", "illustration"];

function page<T extends { id: string }>(all: T[], ask: PageAskV1, known: (x: T) => { name: string; words: string; pinned?: boolean; at: string }) {
	const query = ask.query.trim().toLowerCase();
	const found = all.filter(x => known(x).words.toLowerCase().includes(query));
	const compare = (a: T, b: T) => (ask.sort === "name" ? known(a).name.localeCompare(known(b).name) : Number(BigInt(known(a).at) - BigInt(known(b).at)));
	found.sort((a, b) => Number(known(b).pinned ?? false) - Number(known(a).pinned ?? false) || (ask.descending ? -1 : 1) * compare(a, b) || a.id.localeCompare(b.id));
	const from = ask.cursor ? found.findIndex(x => x.id === ask.cursor) + 1 : 0;
	const items = found.slice(from, from + ask.limit);
	return { items, next: from + ask.limit < found.length ? items.at(-1)!.id : null, total: all.length, matched: found.length };
}

export function createPagesMockHandlers(engine: () => Others): PagesCommands {
	const storyOf = async (id: string) => (await engine().storyListV1(false)).find(s => s.id === id)!;
	/** What the reader of a story sees of it. */
	async function read(id: string): Promise<StoryEvent[]> {
		const story: Story = await storyOf(id);
		const cast = parse(story.metaJson).fromDaily === true ? (await engine().storyListCastV1(id)).map(c => c.personId) : null;
		const events: StoryEvent[] = [];
		for (let afterSeq: string | null = "0"; afterSeq; ) {
			const got: Awaited<ReturnType<Others["storyTimelinePageV1"]>> = await engine().storyTimelinePageV1({ storyId: id, afterSeq, limit: 500 });
			events.push(...got.events);
			afterSeq = got.hasMore ? got.nextAfterSeq : null;
		}
		const { personaId } = story;
		return events.filter(e => e.channel === "scene" || ((!personaId || e.audienceIds.includes(personaId)) && (!cast || e.audienceIds.every(x => x === personaId || cast.includes(x)))));
	}
	async function chaptersOf(id: string) {
		const marks = await engine().chapterListV1(id, []);
		return [{ seq: "0", title: "", afterSeq: "0" }, ...marks.toSorted((a, b) => Number(BigInt(a.afterSeq) - BigInt(b.afterSeq)) || Number(BigInt(a.seq) - BigInt(b.seq)))].map(c => ({ seq: c.seq, title: c.title, after: BigInt(c.afterSeq), first: 0, entries: 0, matched: 0 }));
	}
	const words = (text: string) => stripTags(text).replace(/<(?!\/?(sticker|transfer|call)\b)[^>]*>/gi, " ").replace(/[*_`#]+/g, "").replace(/\s+/g, " ").trim();

	return {
		peoplePageV1: async (ask, filter) => {
			const people = (await engine().storyListPeopleV1(false)).filter(p => !filter.kind || p.kind === filter.kind);
			const rows = people.map(p => {
				const [meta, card] = [parse(p.metaJson), parse(p.cardJson)];
				const body = card.data ?? card;
				return { id: p.id, kind: p.kind, name: p.name, intro: words(body.description ?? "").slice(0, 120), tags: (meta.tags ?? body.tags ?? []) as string[], avatarBlobSha256: meta.assets?.avatarBlobSha256 ?? null, favorite: meta.favorite === true, updatedAtMs: p.updatedAtMs };
			});
			const fits = rows.filter(p => (!filter.favorite || p.favorite) && (!filter.tag || p.tags.includes(filter.tag)));
			return { ...page(fits, ask, p => ({ name: p.name, words: `${p.name} ${p.tags.join(" ")}`, at: p.updatedAtMs })), total: rows.length };
		},
		libraryPageV1: async (ask, filter) => {
			const items = (await engine().libraryListV1(filter.kind ?? null, false)).filter(i => (!filter.scope || i.scope === filter.scope) && (!filter.scopeId || i.scopeId === filter.scopeId) && (filter.enabled == null || i.enabled === filter.enabled));
			const held = (json: string) => {
				const data = parse(json);
				return Object.keys(Array.isArray(data) ? data : (data.entries ?? data.prompts ?? data.stickers ?? data.variables ?? data.attributes ?? data.faces ?? [])).length;
			};
			const { items: shown, ...rest } = page(items, ask, i => ({ name: i.name, words: i.kind === "lorebook" ? i.name + i.dataJson : i.name, at: i.updatedAtMs }));
			return { ...rest, items: shown.map(({ id, kind, name, scope, scopeId, enabled, sortOrder, dataJson, updatedAtMs }) => ({ id, kind, name, scope, scopeId, enabled, sortOrder, entries: held(dataJson), updatedAtMs })) };
		},
		storyPageV1: async (ask, filter) => {
			const live = await engine().storyListV1(false);
			const daily = (s: Story | undefined) => !!s && parse(s.metaJson).daily === true;
			const inside = (s: Story) => parse(s.metaJson).copy !== true && live.some(p => p.id === s.parentId && !daily(p));
			const people = await engine().storyListPeopleV1(false);
			const rows = await Promise.all(
				live.filter(s => !daily(s) && !inside(s)).map(async s => {
					const meta = parse(s.metaJson);
					const [{ text }] = await engine().storyPreviewsV1([s.id]);
					return { id: s.id, title: s.title, personaId: s.personaId, castIds: (await engine().storyListCastV1(s.id)).map(c => c.personId), coverBlobSha256: meta.assets?.backgroundBlobSha256 ?? null, folder: meta.folder?.trim() || null, pinned: meta.pinned === true, branches: live.filter(b => b.parentId === s.id && inside(b)).length, lastWords: text, updatedAtMs: s.updatedAtMs };
				}),
			);
			const fits = rows.filter(s => (!filter.personaId || s.personaId === filter.personaId) && (!filter.personId || s.castIds.includes(filter.personId)) && (!filter.folder || s.folder === filter.folder) && (!filter.branched || s.branches > 0));
			const names = (ids: string[]) => people.filter(p => ids.includes(p.id)).map(p => p.name).join(" ");
			return { ...page(fits, ask, s => ({ name: s.title, words: `${s.title} ${s.folder ?? ""} ${names(s.castIds)}`, pinned: s.pinned, at: s.updatedAtMs })), total: rows.length };
		},
		storyOutlineV1: async ({ storyId, chapterSeq, afterSeq, limit, query, onlySeqs, hitSeqs }) => {
			const chapters = await chaptersOf(storyId);
			const sought = query.trim().toLowerCase();
			let at = 0;
			const all = (await read(storyId)).filter(e => !books.includes(e.kind)).map((e, i) => {
				while (chapters[at + 1] && BigInt(e.seq) > chapters[at + 1].after) at++;
				chapters[at].first ||= i + 1;
				chapters[at].entries++;
				return { chapter: chapters[at], number: i + 1, seq: e.seq, channel: e.channel, words: words(e.body) || (e.actorName ?? "") };
			});
			const matched = all.filter(e => (!onlySeqs || onlySeqs.includes(e.seq)) && (hitSeqs.includes(e.seq) || e.words.toLowerCase().includes(sought)));
			for (const e of matched) e.chapter.matched++;
			const asked = matched.filter(e => (chapterSeq === null || e.chapter.seq === chapterSeq) && BigInt(e.seq) > BigInt(afterSeq ?? 0));
			const entries = asked.slice(0, limit).map(({ chapter: _, ...e }) => ({ ...e, words: e.words.slice(0, 160) }));
			return { chapters: chapters.filter((c, i) => i || c.entries).map(({ after: _, ...c }) => c), entries, next: asked.length > limit ? (entries.at(-1)?.seq ?? null) : null, total: all.length, matched: matched.length };
		},
		storyPositionV1: async (storyId, seq) => (await read(storyId)).filter(e => !books.includes(e.kind) && BigInt(e.seq) <= BigInt(seq)).length,
		storyPicturesV1: async (storyId, beforeSeq, limit, chapterSeq = null) => {
			const chapters = await chaptersOf(storyId);
			const events = await read(storyId);
			const bySeq = new Map(events.map(e => [e.seq, e]));
			const chapterOf = (seq: string) => chapters.findLast(c => BigInt(seq) > c.after)?.seq ?? "0";
			const all = events.toReversed().flatMap(e => {
				const meta = parse(e.metaJson);
				if (e.kind === "illustration") {
					if (!meta.blobSha256) return [];
					let sourceSeq: string | null = null;
					let sourceChapterSeq: string | null = null;
					let channel = e.channel;
					if (Object.prototype.hasOwnProperty.call(meta, "afterSeq")) {
						const raw = meta.afterSeq;
						const parsed = typeof raw === "number" || (typeof raw === "string" && /^\d+$/.test(raw)) ? String(raw) : null;
						if (!parsed || BigInt(parsed) <= 0n || BigInt(parsed) >= BigInt(e.seq)) return [];
						const src = bySeq.get(parsed);
						if (!src || src.deleted || src.purged || books.includes(src.kind)) return [];
						sourceSeq = src.seq;
						sourceChapterSeq = chapterOf(src.seq);
						channel = src.channel;
					}
					return [{ seq: e.seq, sourceSeq, sourceChapterSeq, atMs: e.atMs, sha256: String(meta.blobSha256), channel, chapterSeq: chapterOf(e.seq) }];
				}
				if (books.includes(e.kind)) return [];
				const shas: string[] = Array.isArray(meta.attachments) ? meta.attachments : [];
				const ownChapter = chapterOf(e.seq);
				return shas.map(sha256 => ({ seq: e.seq, sourceSeq: e.seq, sourceChapterSeq: ownChapter, atMs: e.atMs, sha256, channel: e.channel, chapterSeq: ownChapter }));
			});
			const filtered = chapterSeq === null ? all : all.filter(p => p.sourceChapterSeq === chapterSeq);
			const older = filtered.filter(p => !beforeSeq || BigInt(p.seq) < BigInt(beforeSeq));
			const last = older[limit - 1]?.seq;
			const items = older.filter((p, i) => i < limit || p.seq === last);
			return { items, next: older.length > items.length ? items.at(-1)!.seq : null, total: filtered.length };
		},
		storyDeleteEventsV1: async (storyId, seqs) => {
			for (const seq of new Set(seqs)) await engine().storyMutateEventV1({ storyId, seq, mutation: { op: "softDelete" } });
			return null;
		},
	};
}
