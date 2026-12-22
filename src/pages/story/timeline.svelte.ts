import { untrack } from "svelte";
import { SvelteSet } from "svelte/reactivity";
import type { AppState } from "$/app/state.svelte";
import { t } from "$/i18n/index.svelte";
import type { EventRecordV1_Serialize as StoryEvent, HeldDraftV1_Serialize as HeldDraft, TaskRecordV1_Serialize as Task } from "$/lib/bindings";
import { showError } from "$/ui/notices.svelte";

const PAGE = 50;
const SCENE = "scene";
const busy = (task: Task | undefined) => task?.status === "pending" || task?.status === "running";

/** One story on screen: what happened, the reply being written, and what became of the last one. */
export function createTimeline(app: AppState, id: string) {
	const { commands, tasks } = app;
	let all = $state.raw<StoryEvent[]>([]);
	let hasMore = $state(false);
	let loaded = $state(false);
	let starting = $state(false);
	let drafts = $state.raw<HeldDraft[]>([]);
	/** Stays until the finished reply is in the list, so the text never blinks. After a stop it is the only full copy. */
	let live = $state.raw<{ task: string; text: string } | null>(null);
	let loadingOlder = false;
	let refreshes = 0;
	/** The same words sent again after an error are the same request, not a second one. */
	let unsent: { key: string; requestId: string } | null = null;
	const watched = new SvelteSet<string>();
	const settled = new SvelteSet<string>();
	const hidden = new SvelteSet<string>();

	const story = $derived(app.story(id));
	const persona = $derived(story?.personaId ?? null);
	const cast = $derived(app.castOf(id));
	// Letters between other people are not the reader's to see.
	const events = $derived(all.filter(e => e.kind !== "variables" && (e.channel === SCENE || !persona || e.audienceIds.includes(persona))));
	const latest = $derived(
		tasks.snapshot?.tasks.filter(task => task.scopeKey === `story:${id}:${SCENE}`).reduce<Task | undefined>((a, b) => (!a || BigInt(b.createdAtMs) > BigInt(a.createdAtMs) ? b : a), undefined),
	);
	const stopped = $derived.by(() => {
		if (!latest || busy(latest) || latest.status === "completed" || settled.has(latest.id)) return null;
		if (latest.status !== "interrupted" && !watched.has(latest.id)) return null;
		const saved = latest.attempts.at(-1)?.checkpointText ?? "";
		const seen = live?.task === latest.id ? live.text : "";
		return { status: latest.status, error: latest.error, text: seen.length > saved.length ? seen : saved };
	});
	const stamp = $derived(`${app.changes}:${latest?.id}:${latest?.status}`);

	$effect(() => {
		if (!latest || !busy(latest)) return;
		const task = latest.id;
		const text = tasks.progress.get(task)?.cumulativeText;
		untrack(() => {
			watched.add(task);
			if (text || live?.task !== task) live = { task, text: text ?? "" };
		});
	});
	$effect(() => {
		void stamp;
		untrack(() => {
			const task = latest;
			void refresh().then(() => {
				if (task?.status === "completed" && live?.task === task.id) live = null;
			});
		});
	});

	async function refresh() {
		const mine = ++refreshes;
		try {
			const [page, held] = await Promise.all([commands.storyTimelinePageV1({ storyId: id, limit: PAGE }), commands.generateListHeldDraftsV1(id, false)]);
			if (mine !== refreshes) return;
			const from = page.events[0] && BigInt(page.events[0].seq);
			const older = from === undefined ? [] : all.filter(e => BigInt(e.seq) < from);
			const joined = page.hasMore && all.length > 0 && page.events.some(e => e.seq === all.at(-1)?.seq);
			all = joined ? [...older, ...page.events] : page.events;
			if (!joined) hasMore = page.hasMore;
			drafts = held.filter(d => d.channel === SCENE);
			app.keepStory(page.story);
			loaded = true;
		} catch (error) {
			if (mine === refreshes) showError(t("error.load"), error);
		}
	}
	async function older() {
		if (loadingOlder || !hasMore || !all.length) return;
		loadingOlder = true;
		try {
			const first = all[0].seq;
			const page = await commands.storyTimelinePageV1({ storyId: id, beforeSeq: first, limit: PAGE });
			if (all[0]?.seq !== first) return;
			all = [...page.events, ...all];
			hasMore = page.hasMore;
		} catch (error) {
			showError(t("error.load"), error);
		} finally {
			loadingOlder = false;
		}
	}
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
		get events() {
			return events;
		},
		get hasMore() {
			return hasMore;
		},
		get loaded() {
			return loaded;
		},
		get writing() {
			return starting || busy(latest);
		},
		/** The reply so far. Empty while the model has not said anything. */
		get live() {
			if (stopped) return null;
			return live?.text ?? (starting ? "" : null);
		},
		get stopped() {
			return stopped;
		},
		get drafts() {
			return drafts.filter(d => !hidden.has(d.id));
		},
		older,
		/** Sends `text`, or asks for more of the story when there is none. False when nothing was sent. */
		async send(text: string, to: string | null): Promise<boolean> {
			const request = app.generationRequest(id);
			if (starting || busy(latest) || !request) return false;
			starting = true;
			const key = JSON.stringify([text, to]);
			if (unsent?.key !== key) unsent = { key, requestId: crypto.randomUUID() };
			try {
				await settle();
				await commands.generateStartV1({
					...request,
					requestId: unsent.requestId,
					speakerIds: to && !request.narrator ? [to] : cast,
					userMessageBody: text || null,
					userActorId: text ? persona : null,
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
		async stop() {
			if (latest && busy(latest)) await tasks.cancel(latest.id, latest.version);
		},
		dismiss: settle,
		/** Out of sight until the story is opened again. Nothing is decided about it. */
		hide: (draft: HeldDraft) => void hidden.add(draft.id),
		/** Puts what a stopped reply had written into the story. */
		async keep(to: string | null) {
			if (!stopped?.text) return;
			try {
				await commands.storyAppendEventV1({ storyId: id, channel: SCENE, kind: "assistant", actorId: app.generationRequest(id)?.narrator ? null : (to ?? cast[0] ?? null), audienceIds: audience(), body: stopped.text });
				await settle();
				await refresh();
			} catch (error) {
				showError(t("error.save"), error);
			}
		},
		async resolve(draft: HeldDraft, use: boolean) {
			try {
				await commands.generateResolveHeldDraftV1(draft.id, use ? "commit_anyway" : "discard");
			} catch (error) {
				showError(t("error.save"), error);
			}
			await refresh();
		},
	};
}
export type Timeline = ReturnType<typeof createTimeline>;
