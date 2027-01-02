import { untrack } from "svelte";
import { SvelteSet } from "svelte/reactivity";
import { CAUGHT_UP, CHAPTER, ILLUSTRATION, PRESENCE, parse } from "$/app/people";
import type { AppState } from "$/app/state.svelte";
import { t } from "$/i18n/index.svelte";
import type { CardNodeV1 as Node, ChapterMarkerV1 as Chapter, EligiblePartialReplyV1_Serialize as Partial, EventRecordV1_Serialize as StoryEvent, HeldDraftActionV1 as HeldAction, HeldDraftV1_Serialize as HeldDraft, PendingDraftV1 as PendingDraft, TaskRecordV1_Serialize as Task } from "$/lib/bindings";
import { ask } from "$/ui/asking.svelte";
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
/** The story and room a task writes in, after a sync may have moved it to a branch of its own. */
export function placeOfTask(task: Pick<Task, "scopeKey" | "effectiveStoryId">): { storyId: string; channel: string } | null {
	const found = /^story:([^:]+):(.+)$/.exec(task.scopeKey);
	return found && { storyId: task.effectiveStoryId ?? found[1], channel: found[2] };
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

/** Which model wrote it, and how long that took. A stopped reply has no time, and older ones have neither. */
export function writtenOf(event: StoryEvent): { model: string; ms: number | null } | null {
	const kept = parse(event.metaJson).written as { model?: unknown; ms?: unknown } | undefined;
	return typeof kept?.model === "string" && kept.model ? { model: kept.model, ms: typeof kept.ms === "number" ? kept.ms : null } : null;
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
	/** Where what is typed here is kept, for the persona of now. */
	const key = () => app.draftKey(id, channel, room?.others ?? []);
	let all = $state.raw<StoryEvent[]>([]);
	let hasMore = $state(false);
	let loaded = $state(false);
	let revision = $state<string | null>(null);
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
	/** What each request of this session sent, so that a retry asks the same. */
	const asks = new Map<string, { text: string; to: string | null; attachments: string[]; literal: boolean; place: string | null }>();
	/** Where the next message happens, when someone went there before saying anything. */
	let place = $state<string | null>(null);
	/** The retry of a stopped try, kept while it may have to be sent again. */
	let retrying: { of: string; requestId: string } | null = null;
	/** Paid drafts that were written while nobody waited for them. */
	let pending = $state.raw<PendingDraft[]>([]);
	/** Stopped replies that may still be kept, however far back their tasks are. */
	let partials = $state.raw<Partial[]>([]);
	const delivered = new Set<string>();
	const watched = new SvelteSet<string>();
	const settled = new SvelteSet<string>();
	const hidden = new SvelteSet<string>();

	const story = $derived(app.story(id));
	const persona = $derived(story?.personaId ?? null);
	const cast = $derived(room?.others ?? app.hereOf(id));
	const visible = (e: StoryEvent) => e.kind !== "variables" && e.kind !== CHAPTER && e.kind !== ILLUSTRATION && app.sees(id, e);
	const events = $derived(all.filter(visible));
	/** Gathering memories happens in the same place, but is not a reply. */
	const here = (task: Task) => {
		const place = placeOfTask(task);
		return place?.storyId === id && place.channel === channel;
	};
	const latest = $derived(tasks.snapshot?.tasks.filter(task => here(task) && !task.taskType.startsWith("memory_")).reduce<Task | undefined>((a, b) => (!a || BigInt(b.createdAtMs) > BigInt(a.createdAtMs) ? b : a), undefined));
	const act = $derived(actOf(latest));
	const mine = (event: StoryEvent) => event.kind === "user" || (event.actorId !== null && event.actorId === persona);
	/** The reply the story ends with, if it does. */
	const lastReply = $derived.by(() => {
		const last = events.at(-1);
		return last && last.channel === channel && !mine(last) && last.kind !== "transition" && last.kind !== CAUGHT_UP && last.kind !== PRESENCE ? last : null;
	});
	const stopped = $derived.by(() => {
		if (!latest) {
			// Its task is too far back to be listed. The engine still knows it may be kept.
			const partial = partials.find(p => !settled.has(p.taskId));
			return partial ? { status: "interrupted" as const, error: null, text: partial.text, thought: "", act: (partial.mode === "reply" ? null : partial.mode) as Act | null, keep: partial.attemptId, task: null } : null;
		}
		if (busy(latest) || latest.status === "completed" || settled.has(latest.id)) return null;
		const partial = partials.find(p => p.taskId === latest.id);
		const keep = latest.keepEligibility?.canKeep ? latest.keepEligibility.attemptId : (partial?.attemptId ?? null);
		// After a restart nothing was watched here. What the engine says may be kept still shows.
		if (latest.status !== "interrupted" && !watched.has(latest.id) && !keep) return null;
		const saved = latest.attempts.at(-1)?.checkpointText ?? partial?.text ?? "";
		const seen = live?.task === latest.id ? live.text : "";
		// A draft is already in the field.
		if (act?.mode === "ghostwrite" && latest.status === "cancelled") return null;
		return { status: latest.status, error: latest.error, text: seen.length > saved.length ? seen : saved, thought: live?.task === latest.id ? live.thought : "", act: act?.mode ?? null, keep, task: latest };
	});
	/** Also between the end of a reply and its arrival in the list, so that nothing old shows in between. */
	const active = $derived(busy(latest) || (latest?.status === "completed" && live?.task === latest.id));
	const stamp = $derived(`${app.changes}:${latest?.id}:${latest?.status}`);

	// The initial page already uses the saved binding. Only later switches and saves need a refresh.
	let seenPreset: string | undefined;
	$effect(() => {
		const binding = app.library.binding(id);
		if (!binding) return;
		const preset = app.library.get(binding.presetId);
		const current = `${preset?.id}:${preset?.updatedAtMs}`;
		if (seenPreset !== undefined && current !== seenPreset) untrack(() => void refresh());
		seenPreset = current;
	});

	// Another persona, or another view of who may see what: nothing read for the one before stays.
	let epoch = untrack(() => app.personaEpoch);
	$effect(() => {
		const now = app.personaEpoch;
		if (now === epoch) return;
		epoch = now;
		untrack(() => {
			live = null;
			liveLook = null;
			drafts = [];
			pending = [];
			partials = [];
			unsent = null;
			retrying = null;
			asks.clear();
			delivered.clear();
			watched.clear();
			settled.clear();
			hidden.clear();
			void refresh();
		});
	});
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
		if (text && !delivered.has(task.requestId)) {
			delivered.add(task.requestId);
			app.write(key(), text.trim(), { literalDraft: true });
			if (task.status === "completed") void ack(task.requestId);
		}
		if (task.status !== "failed") live = null;
	}
	/** Tells the engine the field has the draft, or the person let it go. */
	async function ack(requestId: string) {
		try {
			await commands.storyAckDraftV1(requestId, ...seal());
			pending = pending.filter(d => d.requestId !== requestId);
		} catch {
			// It is offered again next time, and taken once.
		}
	}
	const seal = (): [string, string] => {
		const { expectedVisibilityEpoch, expectedRestoreGeneration } = app.sealed();
		return [expectedVisibilityEpoch, expectedRestoreGeneration];
	};
	/** Paid drafts nobody took yet go into an empty field at once. Otherwise they wait to be chosen. */
	function takeDrafts(found: PendingDraft[]) {
		const field = key();
		const waiting: PendingDraft[] = [];
		for (const draft of found) {
			if (delivered.has(draft.requestId)) continue;
			if (!app.unsent.get(field) && !waiting.length) {
				delivered.add(draft.requestId);
				app.write(field, draft.text.trim(), { literalDraft: true });
				void ack(draft.requestId);
			} else waiting.push(draft);
		}
		pending = waiting;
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
		const since = app.personaEpoch;
		const stale = () => turn !== refreshes || since !== app.personaEpoch;
		try {
			const [page, held, marks, , found, stoppedOnes] = await Promise.all([
				commands.storyTimelinePageV1({ storyId: id, limit: PAGE, ...only }),
				commands.generateListHeldDraftsV1(id, false),
				room ? [] : commands.chapterListV1(id, []),
				room ? null : app.readAbsent(id),
				commands.storyPendingDraftsV1(id, channel).catch(() => [] as PendingDraft[]),
				commands.storyEligiblePartialRepliesV1(id, channel).catch(() => [] as Partial[]),
			]);
			if (stale()) return refreshing;
			const from = page.events[0] && BigInt(page.events[0].seq);
			const older = from === undefined ? [] : all.filter(e => BigInt(e.seq) < from);
			const joined = page.hasMore && all.length > 0 && page.events.some(e => e.seq === all.at(-1)?.seq);
			const next = joined ? [...older, ...page.events] : page.events;
			const dressed = await dress(next);
			if (stale()) return refreshing;
			looks = dressed;
			all = next;
			revision = page.revision;
			if (!joined) hasMore = page.hasMore;
			drafts = held.filter(d => d.channel === channel);
			partials = stoppedOnes;
			takeDrafts(found);
			chapters = marks.toSorted((a, b) => Number(BigInt(a.afterSeq) - BigInt(b.afterSeq)) || Number(BigInt(a.seq) - BigInt(b.seq)));
			app.keepStory(page.story);
			loaded = true;
		} catch (error) {
			if (!stale()) showError(t("error.load"), error);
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
		if (!latest) {
			for (const partial of partials) settled.add(partial.taskId);
			return;
		}
		if (busy(latest)) return;
		const { id: task, version, status } = latest;
		settled.add(task);
		live = null;
		if (status === "interrupted") await tasks.dismiss(task, version);
	}
	/** The stopped try a new request tries again, with the person's word when it may already have been sent and paid for. */
	async function retryOf(): Promise<{ retryOfAttemptId: string; acknowledgeUnresolvedDispatch: boolean | null } | null | false> {
		const task = stopped?.task;
		const attempt = task?.attempts.at(-1)?.id;
		if (!task || !attempt || (task.status !== "failed" && task.status !== "cancelled" && task.status !== "interrupted")) return null;
		if (!task.hasUnresolvedEffect) return { retryOfAttemptId: attempt, acknowledgeUnresolvedDispatch: null };
		const sure = await ask({ kind: "confirm", title: t("story.again"), body: t("story.againRisk"), yes: t("story.again"), no: t("common.cancel") });
		return sure === null ? false : { retryOfAttemptId: attempt, acknowledgeUnresolvedDispatch: true };
	}
	/** A request id that stays the same while the same try is sent again. */
	function retryId(of: string, make: () => string) {
		if (retrying?.of !== of) retrying = { of, requestId: make() };
		return retrying.requestId;
	}

	return {
		refresh,
		channel,
		get place() {
			return place;
		},
		set place(next: string | null) {
			place = next;
		},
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
			return opening && i === 0 && !hasMore ? [{ seq: "0", title: "", number: 1 }, ...here] : here;
		},
		get firstSeq() {
			return all[0]?.seq;
		},
		get hasMore() {
			return hasMore;
		},
		get revision() {
			return revision;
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
		/** Sends `text`, or asks for more of the story when there is none. `literal` words never become anything but words. False when nothing was sent. */
		async send(text: string, to: string | null, attachments: string[] = [], literal = false, retry: { retryOfAttemptId: string; acknowledgeUnresolvedDispatch: boolean | null } | null = null, where: string | null = place): Promise<boolean> {
			const request = asked();
			if (starting || busy(latest) || !request) return false;
			starting = true;
			const said = JSON.stringify([text, to, attachments, literal, where]);
			const requestId = retry ? retryId(retry.retryOfAttemptId, () => crypto.randomUUID()) : (unsent?.key === said ? unsent : (unsent = { key: said, requestId: crypto.randomUUID() })).requestId;
			const first = retry ? stopped?.task?.requestId : undefined;
			try {
				await settle();
				const { task } = await commands.generateStartV1({
					...request,
					...app.fence(),
					requestId,
					speakerIds: to && !request.narrator ? [to] : cast,
					userMessageBody: text || null,
					userMessageLiteral: literal && !!text,
					userMessageRequestId: text && first ? first : null,
					userActorId: text ? persona : null,
					...(where && !room && { place: where }),
					attachments,
					...retry,
				});
				// The worker may fail before its first pending/running snapshot reaches
				// this view. An accepted submission still belongs to this session.
				watched.add(task.id);
				asks.set(requestId, { text, to, attachments, literal, place: where });
				if (retry) retrying = null;
				else unsent = null;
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
		async act(mode: Act, hint = "", retry: { retryOfAttemptId: string; acknowledgeUnresolvedDispatch: boolean | null } | null = null) {
			const request = asked();
			const target = mode === "ghostwrite" ? null : lastReply;
			if (starting || busy(latest) || !request || (mode !== "ghostwrite" && !target)) return;
			starting = true;
			const make = () => `${mode}:${target?.seq ?? ""}:${crypto.randomUUID()}`;
			const requestId = retry ? retryId(retry.retryOfAttemptId, make) : make();
			if (mode === "ghostwrite") app.drafting.add(requestId);
			try {
				await settle();
				const { task } = await commands.generateActionV1({
					...request,
					...app.fence(),
					requestId,
					speakerIds: target?.actorId && cast.includes(target.actorId) ? [target.actorId] : request.speakerIds,
					action: target ? { mode: mode as "regenerate" | "continue", targetEventSeq: target.seq } : { mode: "ghostwrite", hint: hint || null },
					...retry,
				});
				watched.add(task.id);
				if (retry) retrying = null;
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
				const { expectedVisibilityEpoch, expectedRestoreGeneration } = app.fence();
				await commands.storySelectSwipeV1(id, event.seq, index, expectedVisibilityEpoch, expectedRestoreGeneration);
				await refresh();
			} catch (error) {
				showError(t("error.save"), error);
			}
		},
		async edit(event: StoryEvent, body: string) {
			if (body.trim() && body !== event.body) {
				try {
					await commands.storyMutateEventV1({ storyId: id, seq: event.seq, mutation: { op: "editBody", body }, ...app.fence() });
				} catch (error) {
					showError(t("error.save"), error);
				}
			}
			await refresh();
		},
		/** Adds something without asking for a reply. Words that are `literal` are written as they are and never read as commands or settings. */
		async append(actorId: string | null, body: string, attachments: string[] = [], literal = false, kind?: "user" | "assistant" | "system") {
			const as = kind ?? (actorId === persona ? "user" : "assistant");
			try {
				if (literal) await commands.sendUserMessageV1({ storyId: id, channel, kind: as, actorId, audienceIds: audience(), body, literalDraft: true, attachments, ...app.sealed() });
				else await commands.storyAppendEventV1({ storyId: id, channel, kind: as, actorId, audienceIds: audience(), body, metaJson: attachments.length ? JSON.stringify({ attachments }) : null, ...app.fence() });
				await refresh();
				return true;
			} catch (error) {
				showError(t("error.save"), error);
				return false;
			}
		},
		async remove(seqs: Iterable<string>) {
			try {
				const { expectedVisibilityEpoch, expectedRestoreGeneration } = app.fence();
				await commands.storyDeleteEventsV1(id, [...seqs], expectedVisibilityEpoch, expectedRestoreGeneration);
			} catch (error) {
				showError(t("error.delete"), error);
			}
			await refresh();
		},
		async stop() {
			if (latest && busy(latest)) await tasks.cancel(latest.id, latest.version);
		},
		dismiss: settle,
		/** Asks for what was stopped once more, as a retry of that try, so that it stays one reply. */
		async again() {
			const mode = stopped?.act;
			const retry = await retryOf();
			if (retry === false) return;
			if (mode) return this.act(mode, "", retry);
			const before = stopped?.task && asks.get(stopped.task.requestId);
			await this.send(before?.text ?? "", before?.to ?? null, before?.attachments ?? [], before?.literal ?? false, retry, before ? before.place : place);
		},
		/** Out of sight until the story is opened again. Nothing is decided about it. */
		hide: (draft: HeldDraft) => void hidden.add(draft.id),
		/** Puts what a stopped reply had written into the story, as the engine took it down. Once. */
		async keep() {
			const attempt = stopped?.keep;
			if (!attempt) return;
			try {
				await commands.acceptPartialReplyV1(attempt, ...seal());
				partials = partials.filter(p => p.attemptId !== attempt);
				await Promise.all([tasks.resync(), refresh()]);
				await settle();
			} catch (error) {
				showError(t("error.save"), error);
			}
		},
		/** Paid drafts that waited while the field was in use. */
		get pending() {
			return pending;
		},
		/** Puts a waiting draft into the field, or lets it go. Either way the engine stops offering it. */
		async takeDraft(draft: PendingDraft, use: boolean) {
			delivered.add(draft.requestId);
			if (use) app.write(key(), draft.text.trim(), { literalDraft: true });
			await ack(draft.requestId);
			pending = pending.filter(d => d.requestId !== draft.requestId);
		},
		/** What may be done with a held reply: what it was written for decides. */
		heldActions: (draft: HeldDraft): HeldAction[] => (draft.actionMode === "continue" ? ["commit_anyway", "switch_to_original_swipe_and_continue", "commit_as_new_reply", "discard"] : draft.actionMode === "regenerate" ? ["commit_anyway", "commit_as_new_reply", "discard"] : ["commit_anyway", "discard"]),
		async resolve(draft: HeldDraft, action: HeldAction) {
			try {
				const { expectedVisibilityEpoch, expectedRestoreGeneration } = app.fence();
				await commands.generateResolveHeldDraftV1(draft.id, action, expectedVisibilityEpoch, expectedRestoreGeneration);
			} catch (error) {
				showError(t("error.save"), error);
			}
			await refresh();
		},
	};
}
export type Timeline = ReturnType<typeof createTimeline>;
