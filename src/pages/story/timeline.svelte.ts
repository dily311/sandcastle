import { untrack } from "svelte";
import { SvelteSet } from "svelte/reactivity";
import { CAUGHT_UP, CHAPTER, ILLUSTRATION, PRESENCE, parse } from "$/app/people";
import type { AppState } from "$/app/state.svelte";
import { t } from "$/i18n/index.svelte";
import type { CardNodeV1 as Node, ChapterMarkerV1 as Chapter, EventRecordV1_Serialize as StoryEvent, HeldDraftV1_Serialize as HeldDraft, TaskRecordV1_Serialize as Task } from "$/lib/bindings";
import { showError } from "$/ui/notices.svelte";

const PAGE = 50;
const MAX_OLDER_PAGES = 5;
const SCENE = "scene";
const busy = (task: Task | undefined) => task?.status === "pending" || task?.status === "running";

/** What the engine may be asked for besides a new reply. The id of the request says which, so that it is known after a restart too. */
export type Act = "regenerate" | "continue" | "ghostwrite";
function actOf(task: Task | undefined): { mode: Act; seq: string } | null {
	const found = /^(regenerate|continue|ghostwrite):(\d*):/.exec(task?.requestId ?? "");
	return found && { mode: found[1] as Act, seq: found[2] };
}
export const attachmentsOf = (event: StoryEvent): string[] => {
	const { attachments } = parse(event.metaJson);
	return Array.isArray(attachments) ? attachments.filter(sha => typeof sha === "string") : [];
};

/** What the model thought for an entry, in the try that is on screen. */
export function thoughtOf(event: StoryEvent): { text: string; ms: number } | null {
	const kept = parse(event.metaJson).reasoning as { text?: unknown; ms?: unknown } | undefined;
	return typeof kept?.text === "string" && kept.text ? { text: kept.text, ms: Number(kept.ms) || 0 } : null;
}

/** A conversation outside the scene, and who the person talks to there. */
export interface Room {
	channel: string;
	others: string[];
}

/** One story on screen, or one conversation on its phone: what happened, the reply being written, and what became of the last one. */
export function createTimeline(app: AppState, id: string, room?: Room) {
	const channel = room?.channel ?? SCENE;
	const { commands, tasks } = app;
	const only = room && { channel };
	/** Where what is typed here is kept. */
	const key = room ? `${id}/${channel}` : id;
	let all = $state.raw<StoryEvent[]>([]);
	let hasMore = $state(false);
	let loaded = $state(false);
	let starting = $state(false);
	let drafts = $state.raw<HeldDraft[]>([]);
	let chapters = $state.raw<Chapter[]>([]);
	/** Stays until the finished reply is in the list, so the text never blinks. After a stop it is the only full copy. */
	let live = $state.raw<{ task: string; text: string; thought: string } | null>(null);
	/** Entries as they look, with display regexes and story cards. */
	let looks = $state.raw(new Map<string, Node[]>());
	let liveLook = $state.raw<{ text: string; nodes: Node[] } | null>(null);
	let loadingOlder: Promise<boolean> | null = null;
	let refreshes = 0;
	/** The same words sent again after an error are the same request, not a second one. */
	let unsent: { key: string; requestId: string } | null = null;
	const watched = new SvelteSet<string>();
	const settled = new SvelteSet<string>();
	const hidden = new SvelteSet<string>();

	const story = $derived(app.story(id));
	const persona = $derived(story?.personaId ?? null);
	const cast = $derived(room?.others ?? app.hereOf(id));
	const visible = (e: StoryEvent) => e.kind !== "variables" && e.kind !== CHAPTER && e.kind !== ILLUSTRATION && app.sees(id, e);
	const events = $derived(all.filter(visible));
	/** Gathering memories happens in the same place, but is not a reply. */
	const latest = $derived(
		tasks.snapshot?.tasks.filter(task => task.scopeKey === `story:${id}:${channel}` && !task.taskType.startsWith("memory_")).reduce<Task | undefined>((a, b) => (!a || BigInt(b.createdAtMs) > BigInt(a.createdAtMs) ? b : a), undefined),
	);
	const act = $derived(actOf(latest));
	const mine = (event: StoryEvent) => event.kind === "user" || (event.actorId !== null && event.actorId === persona);
	/** The reply the story ends with, if it does. */
	const lastReply = $derived.by(() => {
		const last = events.at(-1);
		return last && last.channel === channel && !mine(last) && last.kind !== "transition" && last.kind !== CAUGHT_UP && last.kind !== PRESENCE ? last : null;
	});
	const stopped = $derived.by(() => {
		if (!latest || busy(latest) || latest.status === "completed" || settled.has(latest.id)) return null;
		if (latest.status !== "interrupted" && !watched.has(latest.id)) return null;
		const saved = latest.attempts.at(-1)?.checkpointText ?? "";
		const seen = live?.task === latest.id ? live.text : "";
		// A draft is already in the field.
		if (act?.mode === "ghostwrite" && latest.status === "cancelled") return null;
		return { status: latest.status, error: latest.error, text: seen.length > saved.length ? seen : saved, thought: live?.task === latest.id ? live.thought : "", act: act?.mode ?? null };
	});
	/** Also between the end of a reply and its arrival in the list, so that nothing old shows in between. */
	const active = $derived(busy(latest) || (latest?.status === "completed" && live?.task === latest.id));
	const stamp = $derived(`${app.changes}:${latest?.id}:${latest?.status}`);

	$effect(() => {
		if (!latest || !busy(latest)) return;
		const task = latest.id;
		const progress = tasks.progress.get(task);
		untrack(() => {
			watched.add(task);
			if (progress || live?.task !== task) live = { task, text: progress?.cumulativeText ?? "", thought: progress?.reasoning ?? "" };
		});
	});
	$effect(() => {
		void stamp;
		untrack(() => {
			const task = latest;
			if (act?.mode === "ghostwrite" && task && !busy(task)) finishDraft(task);
			void refresh().then(() => {
				if (task?.status === "completed" && live?.task === task.id) live = null;
			});
		});
	});

	// Cards take shape while they are written.
	let drawing = false;
	$effect(() => {
		const text = live?.text ?? "";
		if (drawing || !/<|^\[.+\]\s*[:：]/m.test(text) || liveLook?.text === text) return;
		drawing = true;
		commands
			.storyRenderEntriesV1({ storyId: id, entries: [{ text, fromModel: true, depth: 0 }], streaming: true })
			.then(
				([nodes]) => (liveLook = { text, nodes }),
				() => (liveLook = { text, nodes: [] }),
			)
			.finally(() => (drawing = false));
	});

	/** A draft goes to the field where the person writes, also when they were elsewhere while it was written. */
	function finishDraft(task: Task) {
		if (!app.drafting.delete(task.requestId)) return;
		const outcome = parse(task.resultText ?? "{}");
		const text = task.status === "completed" && typeof outcome.text === "string" ? outcome.text : live?.task === task.id ? live.text : "";
		if (text) app.write(key, text.trim());
		if (task.status !== "failed") live = null;
	}
	const lookKey = (event: StoryEvent) => `${event.seq}:${event.rev}`;
	const AT_ONCE = 200;
	/** Asked for before the entries are shown, so that nothing changes its look afterwards. */
	async function dress(list: StoryEvent[]) {
		const shown = list.filter(e => e.kind !== "variables" && e.kind !== CHAPTER && e.kind !== ILLUSTRATION);
		const next = new Map<string, Node[]>();
		try {
			for (let at = 0; at < shown.length; at += AT_ONCE) {
				const part = shown.slice(at, at + AT_ONCE);
				const entries = part.map((e, i) => ({ text: e.body, fromModel: !mine(e), depth: shown.length - 1 - at - i }));
				const drawn = await commands.storyRenderEntriesV1({ storyId: id, entries, streaming: false });
				part.forEach((e, i) => next.set(lookKey(e), drawn[i]));
			}
		} catch {
			// Without it an entry is still readable as plain Markdown.
		}
		return next;
	}
	/** Settles once what is shown is at least as new as the call. */
	let refreshing: Promise<void> = Promise.resolve();
	function refresh(): Promise<void> {
		return (refreshing = load());
	}
	async function load() {
		const turn = ++refreshes;
		try {
			const [page, held, marks] = await Promise.all([commands.storyTimelinePageV1({ storyId: id, limit: PAGE, ...only }), commands.generateListHeldDraftsV1(id, false), room ? [] : commands.chapterListV1(id, []), room ? null : app.readAbsent(id)]);
			if (turn !== refreshes) return refreshing;
			const from = page.events[0] && BigInt(page.events[0].seq);
			const older = from === undefined ? [] : all.filter(e => BigInt(e.seq) < from);
			const joined = page.hasMore && all.length > 0 && page.events.some(e => e.seq === all.at(-1)?.seq);
			const next = joined ? [...older, ...page.events] : page.events;
			const dressed = await dress(next);
			if (turn !== refreshes) return refreshing;
			looks = dressed;
			all = next;
			if (!joined) hasMore = page.hasMore;
			drafts = held.filter(d => d.channel === channel);
			chapters = marks.toSorted((a, b) => Number(BigInt(a.afterSeq) - BigInt(b.afterSeq)) || Number(BigInt(a.seq) - BigInt(b.seq)));
			app.keepStory(page.story);
			loaded = true;
		} catch (error) {
			if (turn === refreshes) showError(t("error.load"), error);
		}
	}
	function older() {
		return (loadingOlder ??= loadOlder().finally(() => (loadingOlder = null)));
	}
	async function loadOlder(): Promise<boolean> {
		const first = all[0]?.seq;
		if (!hasMore || !first) return false;
		try {
			// Bound each scroll. A search can resume from the raw cursor even
			// when the entire group of pages was hidden.
			let before = first;
			const pages: StoryEvent[][] = [];
			let more: boolean;
			do {
				const page = await commands.storyTimelinePageV1({ storyId: id, beforeSeq: before, limit: PAGE, ...only });
				const cursor = page.events[0]?.seq;
				if (!cursor || BigInt(cursor) >= BigInt(before)) {
					more = false;
					break;
				}
				pages.push(page.events);
				before = cursor;
				more = page.hasMore;
			} while (more && pages.length < MAX_OLDER_PAGES && !pages.at(-1)!.some(visible));
			if (all[0]?.seq !== first) return false;
			const base = all;
			const next = [...pages.reverse().flat(), ...base];
			const dressed = await dress(next);
			if (all !== base) return false;
			looks = dressed;
			all = next;
			hasMore = more;
			return pages.length > 0;
		} catch (error) {
			showError(t("error.load"), error);
			return false;
		}
	}
	/** Nobody narrates on the phone. */
	const asked = () => {
		const request = app.generationRequest(id);
		return request && room ? { ...request, channel, speakerIds: cast, audienceIds: audience(), groupSecretFilter: cast.length > 1, narrator: null } : request;
	};
	const audience = () => [...new Set([persona, ...cast].filter(person => person !== null))];
	/** Hides what is left of the last reply. An interrupted one also has to be closed in the engine. */
	async function settle() {
		if (!latest || busy(latest)) return;
		const { id: task, version, status } = latest;
		settled.add(task);
		live = null;
		if (status === "interrupted") await tasks.dismiss(task, version);
	}

	return {
		refresh,
		get others() {
			return cast;
		},
		/** While another try is written, the one it replaces is out of the way. */
		get events() {
			return active && act?.mode === "regenerate" ? events.filter(e => e.seq !== act.seq) : events;
		},
		/** The chapters that start before entry `i`, or after the last one. */
		chaptersAt(i: number): { seq: string; title: string; number: number }[] {
			const from = i === 0 ? (hasMore ? null : -1n) : BigInt(events[i - 1].seq);
			const to = i < events.length ? BigInt(events[i].seq) : null;
			// What was told before the first chapter counts as one, like in the side panel.
			const opening = chapters.length > 0 && (hasMore || (events.length > 0 && BigInt(events[0].seq) <= BigInt(chapters[0].afterSeq)));
			const here = chapters.flatMap((c, at) => (from !== null && BigInt(c.afterSeq) >= from && (to === null || BigInt(c.afterSeq) < to) ? [{ seq: c.seq, title: c.title, number: at + (opening ? 2 : 1) }] : []));
			return opening && i === 0 && !hasMore ? [{ seq: "0", title: t("chapters.opening"), number: 1 }, ...here] : here;
		},
		get firstSeq() {
			return all[0]?.seq;
		},
		get hasMore() {
			return hasMore;
		},
		get loaded() {
			return loaded;
		},
		get writing() {
			return starting || active;
		},
		/** The reply so far. Empty while the model has not said anything. */
		get live() {
			if (stopped || act?.mode === "continue" || act?.mode === "ghostwrite") return null;
			return live?.text ?? (starting ? "" : null);
		},
		/** What the model has thought so far. */
		get liveThought() {
			return live?.thought ?? "";
		},
		/** What is being added to an entry. */
		get addition() {
			return active && act?.mode === "continue" ? { seq: act.seq, text: live?.text ?? "" } : null;
		},
		/** A draft of the person's own words, while it is written. */
		get draft() {
			return busy(latest) && act?.mode === "ghostwrite" ? (live?.text ?? "") : null;
		},
		/** Pictures drawn for an entry, with the event that holds each. */
		drawnFor: (event: StoryEvent) => all.filter(e => e.kind === ILLUSTRATION && parse(e.metaJson).afterSeq === event.seq).flatMap(e => { const sha = parse(e.metaJson).blobSha256; return typeof sha === "string" ? [{ seq: e.seq, sha256: sha }] : []; }),
		nodesOf: (event: StoryEvent) => looks.get(lookKey(event)),
		/** The reply so far with its cards. Null while it is only words. */
		get liveNodes() {
			return live && liveLook?.nodes.length && live.text.startsWith(liveLook.text) ? liveLook.nodes : null;
		},
		get lastReply() {
			return lastReply;
		},
		mine,
		get stopped() {
			return stopped;
		},
		get drafts() {
			return drafts.filter(d => !hidden.has(d.id));
		},
		older,
		/** Sends `text`, or asks for more of the story when there is none. False when nothing was sent. */
		async send(text: string, to: string | null, attachments: string[] = []): Promise<boolean> {
			const request = asked();
			if (starting || busy(latest) || !request) return false;
			starting = true;
			const key = JSON.stringify([text, to, attachments]);
			if (unsent?.key !== key) unsent = { key, requestId: crypto.randomUUID() };
			try {
				await settle();
				await commands.generateStartV1({
					...request,
					requestId: unsent.requestId,
					speakerIds: to && !request.narrator ? [to] : cast,
					userMessageBody: text || null,
					userActorId: text ? persona : null,
					attachments,
				});
				unsent = null;
				await Promise.all([tasks.resync(), refresh()]);
				return true;
			} catch (error) {
				showError(t("error.send"), error);
				return false;
			} finally {
				starting = false;
			}
		},
		/** Asks for another try at the last reply, more of it, or a draft of the person's next words. */
		async act(mode: Act, hint = "") {
			const request = asked();
			const target = mode === "ghostwrite" ? null : lastReply;
			if (starting || busy(latest) || !request || (mode !== "ghostwrite" && !target)) return;
			starting = true;
			const requestId = `${mode}:${target?.seq ?? ""}:${crypto.randomUUID()}`;
			if (mode === "ghostwrite") app.drafting.add(requestId);
			try {
				await settle();
				await commands.generateActionV1({
					...request,
					requestId,
					speakerIds: target?.actorId && cast.includes(target.actorId) ? [target.actorId] : request.speakerIds,
					action: target ? { mode: mode as "regenerate" | "continue", targetEventSeq: target.seq } : { mode: "ghostwrite", hint: hint || null },
				});
				await tasks.resync();
			} catch (error) {
				app.drafting.delete(requestId);
				showError(t("error.send"), error);
			} finally {
				starting = false;
			}
		},
		async swipe(event: StoryEvent, index: number) {
			try {
				await commands.storySelectSwipeV1(id, event.seq, index, null, null);
				await refresh();
			} catch (error) {
				showError(t("error.save"), error);
			}
		},
		async edit(event: StoryEvent, body: string) {
			if (body.trim() && body !== event.body) {
				try {
					await commands.storyMutateEventV1({ storyId: id, seq: event.seq, mutation: { op: "editBody", body } });
				} catch (error) {
					showError(t("error.save"), error);
				}
			}
			await refresh();
		},
		/** Adds something without asking for a reply. */
		async append(actorId: string | null, body: string, attachments: string[] = []) {
			try {
				await commands.storyAppendEventV1({ storyId: id, channel, kind: actorId === persona ? "user" : "assistant", actorId, audienceIds: audience(), body, metaJson: attachments.length ? JSON.stringify({ attachments }) : null });
				await refresh();
				return true;
			} catch (error) {
				showError(t("error.save"), error);
				return false;
			}
		},
		async remove(seqs: Iterable<string>) {
			try {
				await commands.storyDeleteEventsV1(id, [...seqs], null, null);
			} catch (error) {
				showError(t("error.delete"), error);
			}
			await refresh();
		},
		async stop() {
			if (latest && busy(latest)) await tasks.cancel(latest.id, latest.version);
		},
		dismiss: settle,
		/** Asks for what was stopped once more. */
		async again() {
			const mode = stopped?.act;
			if (mode) await this.act(mode);
			else await this.send("", null);
		},
		/** Out of sight until the story is opened again. Nothing is decided about it. */
		hide: (draft: HeldDraft) => void hidden.add(draft.id),
		/** Puts what a stopped reply had written into the story. */
		async keep(to: string | null) {
			if (!stopped?.text) return;
			const { text, thought } = stopped;
			const metaJson = thought && JSON.stringify({ reasoning: { text: thought, ms: 0 } });
			try {
				if (act?.mode === "continue") {
					const event = events.find(e => e.seq === act.seq);
					if (event) await commands.storyMutateEventV1({ storyId: id, seq: event.seq, mutation: { op: "editBody", body: `${event.body} ${text}` } });
				} else await commands.storyAppendEventV1({ storyId: id, channel, kind: "assistant", actorId: asked()?.narrator ? null : (to ?? cast[0] ?? null), audienceIds: audience(), body: text, metaJson: metaJson || null });
				await refresh();
				await settle();
			} catch (error) {
				showError(t("error.save"), error);
			}
		},
		async resolve(draft: HeldDraft, use: boolean) {
			try {
				await commands.generateResolveHeldDraftV1(draft.id, use ? "commit_anyway" : "discard", null, null);
			} catch (error) {
				showError(t("error.save"), error);
			}
			await refresh();
		},
	};
}
export type Timeline = ReturnType<typeof createTimeline>;
