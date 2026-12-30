import { untrack } from "svelte";
import type { EventRecordV1_Serialize as StoryEvent, StoryRecordV1_Serialize as Story } from "$/lib/bindings";
import type { ReadingPosition } from "$/app/game.svelte";
import type { MusicPlace } from "$/app/music.svelte";
import { chapterNotesOf } from "$/app/people";
import { stripTags } from "$/app/side/moments";
import type { AppState } from "$/app/state.svelte";
import { blocksOf } from "$/pages/story/blocks";
import { keepPlace, placeOf } from "$/pages/story/places";
import { choicesOf } from "$/pages/story/rendered";
import { attachmentsOf, type Timeline } from "$/pages/story/timeline.svelte";
import { canonical, gameOf } from "./meta/gameMeta";
import { beatAt, beatsOf, hashOf, type Beat, type Fits } from "./vn/beats";
import { cueAt, stageOf, type Mark } from "./vn/direction";
import { lengthOf, unitsOf, type Unit, type Voice } from "./vn/vnParser";

/** Before the box was measured. */
const ROUGHLY: Fits = text => lengthOf(text) <= 120;
const END = Number.MAX_SAFE_INTEGER;
const FINISHED = /^[\s\S]*[.!?…。！？]["'”’」』)\]]*(?=\s|$)/;

/** While words still come in, only whole sentences are read out. */
export function finished(units: Unit[]): Unit[] {
	const last = units.at(-1);
	if (last?.kind !== "words") return units;
	const whole = FINISHED.exec(last.text)?.[0];
	return whole ? [...units.slice(0, -1), { ...last, text: whole }] : units.slice(0, -1);
}

/** Reads a story one box of words at a time. The place is kept in letters of the entry, so it holds when the box changes. Nothing here asks a model for anything. */
export function createPlayer(app: AppState, story: () => Story, timeline: Timeline, onmove: (at: MusicPlace) => void) {
	const id = untrack(() => story().id);
	/** Null follows the end of the story. */
	let at = $state.raw<{ seq: string; offset: number } | null>(null);
	let opened = $state(false);
	let fits = $state.raw<Fits>(ROUGHLY);
	let liveOffset = $state(0);
	let preview = $state<string | null>(null);
	const marks = $state<Record<string, Mark>>({});
	const markKey = (event: StoryEvent) => `${event.uid}:${event.rev}`;

	const game = $derived(gameOf(story()));
	const blocks = $derived(blocksOf(timeline.events, i => timeline.chaptersAt(i).length > 0));
	const index = $derived.by(() => {
		if (!at) return blocks.length - 1;
		const seq = BigInt(at.seq);
		return Math.max(0, blocks.findLastIndex(b => BigInt(b.seq) <= seq));
	});
	const block = $derived(blocks[index]);
	const event = $derived<StoryEvent | undefined>(block && timeline.events[block.at]);
	const voiceOf = (e: StoryEvent): Voice | null => (e.kind === "transition" || !e.actorId ? null : { personId: e.actorId, name: app.person(e.actorId)?.name ?? e.actorName ?? "", mood: "" });
	const nodesOf = (e: StoryEvent) => timeline.nodesOf(e) ?? [{ kind: "markdown" as const, text: stripTags(e.body), props: {}, children: [] }];
	const beats = $derived.by<Beat[]>(() => {
		if (!event || block.talk) return [];
		const read = beatsOf(unitsOf(nodesOf(event), voiceOf(event)), fits);
		return read.length ? read : [{ kind: "words", voice: voiceOf(event), text: "", at: 0 }];
	});
	const beatIndex = $derived(beatAt(beats, at?.offset ?? END));

	const writer = $derived(app.telling(id).view === "characters" ? app.person(app.hereOf(id)[0] ?? null) : undefined);
	const liveBeats = $derived.by<Beat[]>(() => {
		if (at || !timeline.live) return [];
		const teller = writer && app.hereOf(id).length === 1 ? { personId: writer.id, name: writer.name, mood: "" } : null;
		const nodes = timeline.liveNodes ?? [{ kind: "markdown" as const, text: stripTags(timeline.live, true), props: {}, children: [] }];
		return beatsOf(finished(unitsOf(nodes, teller)), fits);
	});
	const liveIndex = $derived(beatAt(liveBeats, liveOffset));
	const speaking = $derived(liveBeats.length > 0);
	const beat = $derived<Beat | undefined>(speaking ? liveBeats[liveIndex] : beats[beatIndex]);
	const atEnd = $derived(!timeline.writing && index === blocks.length - 1 && beatIndex >= beats.length - 1);
	/** Written while the last box is on screen: what comes next has not come yet. */
	const waiting = $derived(timeline.writing && !at && (!speaking || liveIndex >= liveBeats.length - 1));

	/** The last place anyone named up to the entry, by its usual name. A place gone to before anything was said there comes first. */
	const placeUpTo = (from: number) => {
		for (let i = from; i >= 0; i--) {
			const said = timeline.events[i];
			if (said.channel === "scene" && said.place?.trim()) return canonical(game, said.place);
		}
		return null;
	};
	const went = $derived(preview ?? (atEnd || timeline.writing ? timeline.place : null));
	const place = $derived(went !== null ? canonical(game, went) : block ? placeUpTo(block.at) : null);
	const chapter = $derived.by(() => {
		for (let i = block?.at ?? -1; i >= 0; i--) {
			const found = timeline.chaptersAt(i).at(-1);
			if (found) return found.seq;
		}
		return "0";
	});
	const mark = $derived(event ? (marks[markKey(event)] ?? null) : null);
	const cue = $derived(event && !speaking ? cueAt(stageOf(event, mark), beat?.at ?? 0) : {});
	const backdrop = $derived((went === null ? cue.background?.blobSha256 : undefined) ?? (place ? game.backgrounds[place]?.blobSha256 : undefined) ?? chapterNotesOf(story()).banners[chapter] ?? null);
	const picture = $derived(cue.cg?.blobSha256 ?? (event && !speaking ? (timeline.drawnFor(event)[0]?.sha256 ?? attachmentsOf(event)[0]) : undefined) ?? null);

	async function measure(e: StoryEvent): Promise<Mark> {
		const known = marks[markKey(e)];
		if (known) return known;
		const [textHash, tries] = await Promise.all([hashOf(e.body), app.commands.storyListSwipesV1(id, e.seq).catch(() => [])]);
		return (marks[markKey(e)] = { textHash, activeSwipe: tries.find(one => one.isActive)?.swipeIndex ?? 0 });
	}
	const reach = async (seq: string) => {
		while (timeline.hasMore && timeline.firstSeq && BigInt(timeline.firstSeq) > BigInt(seq)) if (!(await timeline.older())) break;
	};
	/** Where the story was left, in whichever view that was. */
	async function open() {
		const saved = app.game.positionOf(id, story().personaId);
		const left = placeOf(id);
		if (saved && (saved.seq === left || (left === null && saved.seq === timeline.events.at(-1)?.seq))) {
			await reach(saved.seq);
			const found = timeline.events.find(e => e.uid === saved.eventUid);
			if (found) {
				const now = await measure(found);
				const same = now.textHash === saved.textHash && now.activeSwipe === saved.activeSwipe;
				at = { seq: found.seq, offset: same ? saved.textOffset : 0 };
			} else at = { seq: saved.seq, offset: END };
		} else if (left) {
			await reach(left);
			at = { seq: left, offset: 0 };
		}
		opened = true;
	}
	$effect(() => {
		if (timeline.loaded) untrack(() => void open());
	});

	let turn = 0;
	$effect(() => {
		const [e, offset, going, last] = [event, beat?.at ?? 0, preview ?? (atEnd ? timeline.place : null), atEnd];
		if (!opened || !e || speaking) return;
		const mine = ++turn;
		untrack(() => {
			void measure(e).then(found => {
				if (mine !== turn) return;
				const next: ReadingPosition = { eventUid: e.uid, seq: e.seq, ...found, textOffset: offset };
				app.game.keepPosition(id, story().personaId, next);
				keepPlace(id, last ? null : e.seq);
				onmove({ anchor: e.channel === "scene" ? next : null, previewPlace: going });
			});
		});
	});

	/** From the last box on, the reply is read as it comes. When it is there, reading goes on in the entry it became. */
	let before: { seq: string; offset: number } | null = null;
	let heard = false;
	let busy = false;
	$effect(() => {
		const [writing, live] = [timeline.writing, timeline.live !== null];
		untrack(() => {
			if (writing && !busy) {
				busy = true;
				heard = false;
				before = null;
				if (!at || (index === blocks.length - 1 && beatIndex >= beats.length - 1)) {
					before = event ? { seq: event.seq, offset: beat?.at ?? 0 } : null;
					at = null;
					liveOffset = 0;
				}
			}
			if (live) heard = true;
			if (writing || !busy) return;
			busy = false;
			const last = timeline.events.at(-1);
			if (at || !last || timeline.mine(last) || timeline.stopped) return;
			if (heard) at = { seq: last.seq, offset: liveOffset };
			else if (before?.seq === last.seq) at = before;
		});
	});
	$effect(() => {
		const sought = app.sought;
		if (sought?.story !== id || !opened) return;
		untrack(() => {
			app.found();
			void reach(sought.seq).then(() => (at = { seq: sought.seq, offset: 0 }));
		});
	});

	return {
		get game() {
			return game;
		},
		get opened() {
			return opened;
		},
		get beat() {
			return beat;
		},
		get event() {
			return event;
		},
		/** What was said on the phone, shown as one card in its place among the lines. */
		get talk() {
			return speaking ? null : (block?.talk ?? null);
		},
		get atEnd() {
			return atEnd;
		},
		get waiting() {
			return waiting;
		},
		get writer() {
			return writer;
		},
		get place() {
			return place;
		},
		get backdrop() {
			return backdrop;
		},
		get picture() {
			return picture;
		},
		get characters() {
			return cue.characters ?? null;
		},
		get mark() {
			return mark;
		},
		/** How the entry on screen is staged, when that was made for its words. */
		get stage() {
			return event ? stageOf(event, mark) : null;
		},
		get lastBeat() {
			return beatIndex >= beats.length - 1;
		},
		/** Whether what is on screen is part of the story already. */
		get settled() {
			return !speaking;
		},
		get transition() {
			return cue.transition ?? "fade";
		},
		get choices() {
			return atEnd && event && !timeline.mine(event) ? choicesOf(nodesOf(event)) : [];
		},
		/** What can be read again, oldest first. */
		get lines() {
			return blocks.slice(0, index + 1);
		},
		set fits(next: Fits) {
			fits = next;
		},
		/** A place someone looks at on the map. Nothing happens there yet. */
		get preview() {
			return preview;
		},
		set preview(next: string | null) {
			preview = next;
		},
		/** False when there is nothing after this yet. */
		next(): boolean {
			if (speaking) {
				if (liveIndex >= liveBeats.length - 1) return false;
				liveOffset = liveBeats[liveIndex + 1].at;
				return true;
			}
			if (!block) return false;
			if (beatIndex < beats.length - 1) at = { seq: block.seq, offset: beats[beatIndex + 1].at };
			else if (index < blocks.length - 1) at = { seq: blocks[index + 1].seq, offset: 0 };
			else return false;
			return true;
		},
		async back(): Promise<void> {
			if (speaking && liveIndex > 0) return void (liveOffset = liveBeats[liveIndex - 1].at);
			if (!block) return;
			if (!speaking && beatIndex > 0) return void (at = { seq: block.seq, offset: beats[beatIndex - 1].at });
			const seq = block.seq;
			if (index === 0 && !(await timeline.older())) return;
			const now = blocks.findIndex(b => b.seq === seq);
			if (now > 0) at = { seq: blocks[now - 1].seq, offset: END };
		},
		toEnd: () => void (at = null),
		goTo: (seq: string) => void (at = { seq, offset: 0 }),
		async send(text: string, attachments: string[] = [], literal = false, to: string | null = null) {
			at = null;
			liveOffset = 0;
			return timeline.send(text, to, attachments, literal);
		},
	};
}
export type Player = ReturnType<typeof createPlayer>;
