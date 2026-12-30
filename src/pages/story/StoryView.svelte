<script lang="ts">
	import StatusSticker from "$/app/StatusSticker.svelte";
	import Status from "$/app/side/Status.svelte";
	import { tick, untrack } from "svelte";
	import { SvelteMap, SvelteSet } from "svelte/reactivity";
	import type { EventRecordV1_Serialize as StoryEvent, StoryRecordV1_Serialize as Story } from "$/lib/bindings";
	import { assetsOf, lookOf } from "$/app/people";
	import { bgmConfigOf } from "$/app/music";
	import MusicMiniPlayer from "$/app/MusicMiniPlayer.svelte";
	import ArtSlot from "$/app/ArtSlot.svelte";
	import { lookStyle } from "$/app/side/look";
	import { useApp } from "$/app/state.svelte";
	import { explain } from "$/i18n/errors";
	import { t } from "$/i18n/index.svelte";
	import NameDialog from "$/ui/NameDialog.svelte";
	import Button from "$/ui/Button.svelte";
	import type { MenuItem } from "$/ui/Menu.svelte";
	import { showError, showInfo } from "$/ui/notices.svelte";
	import { plain, stripTags } from "$/app/side/moments";
	import Dialog from "$/ui/Dialog.svelte";
	import IconButton from "$/ui/IconButton.svelte";
	import Markdown from "$/ui/Markdown.svelte";
	import { blocksOf } from "./blocks";
	import CardDialog, { type CardText } from "./CardDialog.svelte";
	import ChapterHead from "./ChapterHead.svelte";
	import Composer from "./Composer.svelte";
	import DrawDialog from "./DrawDialog.svelte";
	import Entry from "./Entry.svelte";
	import { createMeasures } from "./measures.svelte";
	import { rangeOf, type Passage } from "./passages";
	import Rendered from "./Rendered.svelte";
	import { keepPlace, placeOf } from "./places";
	import Picture from "$/ui/Picture.svelte";
	import SelectionBar from "./SelectionBar.svelte";
	import Speaker from "./Speaker.svelte";
	import Thoughts from "./Thoughts.svelte";
	import Swipes from "./Swipes.svelte";
	import TalkLine from "./TalkLine.svelte";
	import TimeMark from "./TimeMark.svelte";
	import UsedMemories from "./UsedMemories.svelte";
	import { attachmentsOf, createTimeline } from "./timeline.svelte";

	let { story }: { story: Story } = $props();
	const app = useApp();
	const timeline = createTimeline(app, untrack(() => story.id));
	const measures = createMeasures(app, untrack(() => story.id), timeline);
	const blocks = $derived(blocksOf(timeline.events, i => timeline.chaptersAt(i).length > 0));
	/** For how long ago things were written. */
	let now = $state(Date.now());
	$effect(() => {
		const timer = setInterval(() => (now = Date.now()), 60_000);
		return () => clearInterval(timer);
	});
	/** Story time that passes between two entries before it is worth saying. */
	const GAP = 30 * 60_000;
	/** How close to the end still counts as reading the end. */
	const NEAR = 80;
	let scroller = $state<HTMLElement>();
	let atEnd = $state(true);
	let target = $state<string | null>(null);
	/** The entry someone asked to see, marked for a moment. */
	let marked = $state<string | null>(null);
	const look = $derived(lookStyle(lookOf(story)));

	$effect(() => {
		const sought = app.sought;
		if (sought?.story === story.id && timeline.loaded) untrack(() => void find(sought.seq, sought.words));
	});
	/** Back to where the reader was, once the story is there. */
	let returned = false;
	$effect(() => {
		if (!timeline.loaded || returned) return;
		returned = true;
		const seq = placeOf(story.id);
		if (seq && !app.sought) untrack(() => void find(seq, "", true));
	});
	let leaving: ReturnType<typeof setTimeout>;
	function remember() {
		clearTimeout(leaving);
		leaving = setTimeout(() => {
			if (!scroller) return;
			const top = scroller.getBoundingClientRect().top;
			const first = [...scroller.querySelectorAll<HTMLElement>("[data-seq]")].find(e => e.getBoundingClientRect().bottom > top);
			keepPlace(story.id, atEnd ? null : (first?.dataset.seq ?? null));
		}, 300);
	}
	async function find(seq: string, words: string, quietly = false) {
		app.found();
		const wanted = BigInt(seq);
		while (timeline.hasMore && timeline.firstSeq && BigInt(timeline.firstSeq) > wanted) {
			if (!(await timeline.older())) break;
		}
		// What is not shown itself is at the next thing that is.
		const entry = timeline.events.find(e => BigInt(e.seq) >= wanted) ?? timeline.events.at(-1);
		if (!entry) return;
		atEnd = false;
		const shown = blocks.find(b => b.talk?.events.includes(entry))?.seq ?? entry.seq;
		if (!quietly) marked = shown;
		await tick();
		const element = scroller?.querySelector(`[data-seq="${shown}"]`);
		element?.scrollIntoView?.({ block: quietly ? "start" : "center" });
		// A long entry may have the words out of sight.
		const passage = words && element && rangeOf(element, words)?.getBoundingClientRect?.();
		if (passage && scroller) scroller.scrollTop += passage.top - scroller.getBoundingClientRect().top - scroller.clientHeight / 2;
		setTimeout(() => marked === shown && (marked = null), 2000);
	}

	/** The words went under the buttons of the page, past the head of the first chapter. */
	let past = $state(false);
	/** On a phone the buttons and the field leave while someone reads on, and come back with a pull up, a press, or the end. */
	const FAR = 24;
	const BACK = 12;
	let quiet = $state(false);
	let below = $state(0);
	let touched = false;
	let last = 0;
	let run = 0;
	const busy = () => editing !== null || picked !== null || !window.getSelection()?.isCollapsed || !!document.querySelector("textarea:focus, input:focus, [popover][data-region], dialog[open]");
	function readOn() {
		if (!scroller) return;
		const step = scroller.scrollTop - last;
		last = scroller.scrollTop;
		run = step > 0 === run > 0 ? run + step : step;
		if (!app.layout.narrow || atEnd || last <= 0 || run < -BACK) quiet = false;
		else if (touched && run > FAR && !busy()) quiet = true;
	}
	$effect(() => {
		document.documentElement.toggleAttribute("data-quiet", quiet);
		return () => document.documentElement.removeAttribute("data-quiet");
	});
	const tallAs = (element: HTMLElement) => {
		if (typeof ResizeObserver === "undefined") return;
		const watch = new ResizeObserver(() => (below = element.offsetHeight));
		watch.observe(element);
		return () => watch.disconnect();
	};
	const backdrop = $derived(app.settings?.messageLook.style === "stage" && !app.notify?.disguiseMode ? assetsOf(story).background : null);
	const toEnd = () => scroller?.scrollTo({ top: scroller.scrollHeight });
	async function onscroll() {
		if (!scroller) return;
		atEnd = scroller.scrollHeight - scroller.scrollTop - scroller.clientHeight < NEAR;
		const head = scroller.querySelector<HTMLElement>("[data-region=chapter]:first-child");
		past = scroller.scrollTop > Math.max(0, (head?.offsetHeight ?? 0) - 2 * parseFloat(getComputedStyle(scroller).scrollPaddingTop || "0"));
		remember();
		readOn();
		if (scroller.scrollTop > 600 || !timeline.hasMore) return;
		const fromEnd = scroller.scrollHeight - scroller.scrollTop;
		const count = timeline.events.length;
		await timeline.older();
		await tick();
		// Older entries push the page down. Stay on the same words.
		if (scroller && timeline.events.length !== count) scroller.scrollTop = scroller.scrollHeight - fromEnd;
	}
	/** Follows growing text, and the keyboard, for as long as the reader is at the end. */
	function follow(content: HTMLElement) {
		if (typeof ResizeObserver === "undefined") return;
		const watch = new ResizeObserver(() => untrack(() => atEnd) && toEnd());
		watch.observe(content);
		watch.observe(content.parentElement!);
		return () => watch.disconnect();
	}
	async function send(text: string, attachments: string[] = [], literal = false) {
		atEnd = true;
		return timeline.send(text, target, attachments, literal);
	}
	const heldLabel = { commit_anyway: "story.useHeld", switch_to_original_swipe_and_continue: "story.heldSwitch", commit_as_new_reply: "story.heldNew", discard: "story.discard" } as const;
	const reading = $derived(app.reading.has(story.id));
	/** Entries marked for deletion, while they are being picked. */
	let picked = $state.raw<SvelteSet<string> | null>(null);
	async function removePicked() {
		const seqs = [...(picked ?? [])];
		picked = null;
		await timeline.remove(seqs);
	}
	const reader = $derived(app.readerOf(story.id));
	const bookmarks = $derived(app.marks.of(story.id));
	$effect(() => void app.marks.load(story.id, reader));
	let editing = $state<string | null>(null);
	let card = $state.raw<CardText | null>(null);
	/** An entry that something new starts at, while its name is asked. */
	let naming = $state.raw<{ event: StoryEvent; kind: "branch" | "chapter" } | null>(null);
	/** Entries shown in the other language, until the story is left. */
	const translated = new SvelteMap<string, string>();
	const media = $derived(app.settings?.media);
	let drawing = $state.raw<StoryEvent | null>(null);
	async function translate(event: StoryEvent) {
		const key = `${event.seq}:${event.rev}`;
		if (translated.delete(key)) return;
		try {
			const [text] = await app.commands.translateV1({ texts: [stripTags(event.body)], language: null, refresh: false, storyId: story.id, ...app.fence() });
			translated.set(key, text);
		} catch (error) {
			showError(t("error.translate"), error);
		}
	}
	function toolsFor(event: StoryEvent): MenuItem[] {
		const key = `${event.seq}:${event.rev}`;
		const playback = `${story.id}:${key}`;
		return [
			...(media?.translation.enabled ? [{ label: t(translated.has(key) ? "entry.original" : "entry.translate"), icon: "translate" as const, run: () => translate(event) }] : []),
			...(media?.speech.enabled ? [{ label: t(app.speech.speaking === playback ? "entry.quiet" : "entry.speak"), icon: "speaker" as const, run: () => (app.speech.speaking === playback ? app.speech.stop() : void app.speech.say(playback, translated.get(key) ?? stripTags(event.body), event.actorId, { storyId: story.id, channel: "scene" })) }] : []),
			...(media?.image.enabled && !reading ? [{ label: t("entry.draw"), icon: "image" as const, run: () => (drawing = event) }] : []),
		].map((item, i) => ({ ...item, separated: i === 0 }));
	}
	let recalling = $state.raw<StoryEvent | null>(null);
	let removing = $state.raw<StoryEvent | null>(null);

	async function copy(text: string) {
		try {
			await navigator.clipboard.writeText(text);
			showInfo(t("entry.copied"));
		} catch (error) {
			showError(t("error.copy"), error);
		}
	}
	const cardOf = (event: StoryEvent, text = stripTags(event.body)): CardText => ({ text, at: Number(event.atMs) });
	const at = (p: Passage) => timeline.events.find(e => e.seq === p.seq);
	function menuOf(event: StoryEvent): MenuItem[] {
		if (reading) return [{ label: t("entry.copy"), icon: "copy", run: () => copy(stripTags(event.body)) }, { label: t("entry.card"), icon: "card", run: () => (card = cardOf(event)) }, ...toolsFor(event)];
		const kept = bookmarks.find(b => b.seq === event.seq && !b.text);
		return [
			{ label: t("entry.copy"), icon: "copy", run: () => copy(stripTags(event.body)) },
			{ label: t("entry.edit"), icon: "edit", disabled: timeline.writing, run: () => (editing = event.seq) },
			...(reader && event.audienceIds.includes(reader) ? [{ label: t(kept ? "entry.unbookmark" : "entry.bookmark"), icon: "bookmark" as const, separated: true, run: () => (kept ? app.marks.remove(story.id, reader, kept.id) : app.marks.add(story.id, reader, event)) }] : []),
			{ label: t("entry.card"), icon: "card", run: () => (card = cardOf(event)) },
			...(timeline.mine(event) || event.kind === "transition" ? [] : [{ label: t("entry.memories"), icon: "memory" as const, run: () => (recalling = event) }]),
			{ label: t("entry.branch"), icon: "branch", separated: true, run: () => (naming = { event, kind: "branch" }) },
			{ label: t("entry.chapter"), icon: "list", run: () => (naming = { event, kind: "chapter" }) },
			...toolsFor(event),
			{ label: t("entry.delete"), icon: "trash", danger: true, separated: true, disabled: timeline.writing, run: () => (removing = event) },
		];
	}
	async function named(name: string) {
		const now = naming!;
		naming = null;
		if (now.kind === "branch") return app.split(story.id, "branch", { seq: now.event.seq, title: name });
		const i = timeline.events.findIndex(e => e.seq === now.event.seq);
		const audienceIds = [...new Set([story.personaId, ...app.castOf(story.id)].filter(id => id !== null))];
		try {
			await app.commands.chapterSplitV1({ storyId: story.id, afterSeq: timeline.events[i - 1]?.seq ?? "0", title: name, audienceIds, ...app.fence() });
		} catch (error) {
			showError(t("error.save"), error);
		}
		app.touch();
	}
	/** What the person said next. */
	const answerTo = (i: number) => {
		const next = timeline.events[i + 1];
		return next && timeline.mine(next) ? next.body : null;
	};
	const replies = $derived(!reading && !picked && !timeline.writing ? timeline.lastReply : null);
	/** Whether the time is worth saying before a block. */
	const timeOf = (b: number) => {
		const at = (block: number) => Number(timeline.events[blocks[block].at].atMs);
		return b === 0 ? !timeline.hasMore && !headless : Math.abs(at(b) - at(b - 1)) >= GAP;
	};
	/** Nothing was parted into chapters, so the story itself has the head. */
	const headless = $derived(!timeline.hasMore && timeline.events.length > 0 && !timeline.events.some((_, i) => timeline.chaptersAt(i).length) && !timeline.chaptersAt(timeline.events.length).length);
	const beganAt = (i: number) => {
		const first = timeline.events[i];
		return first ? Number(first.atMs) : null;
	};
	const writer = $derived(app.telling(story.id).view === "characters" ? app.person(target ?? app.castOf(story.id)[0] ?? null) : undefined);
	const showMusic = $derived(!app.notify?.disguiseMode && (app.music.current !== null || app.music.statusKind !== "idle" || bgmConfigOf(story).enabled));
	/** Earlier replies may supply the active cue even when the newest reply stays unchanged. */
	const sceneVersion = $derived(timeline.events.map(e => `${e.uid}:${e.rev}`).join("|"));
	$effect(() => {
		const id = story.id;
		void [app.personaEpoch, app.restoreGeneration, app.visibilityEpoch];
		untrack(() => app.music.enterStory(id));
	});
	$effect(() => {
		if (!timeline.loaded) return;
		void [timeline.revision, sceneVersion, story.id, story.metaJson, app.personaEpoch, app.restoreGeneration, app.visibilityEpoch];
		untrack(() => void app.music.syncStory(story.id, "scene"));
	});
	$effect(() => () => app.music.leaveStory());
</script>

{#snippet chapters(i: number)}{#each timeline.chaptersAt(i) as chapter (chapter.seq)}<ChapterHead {story} {...chapter} at={beganAt(i)} fixed={reading || picked !== null} />{/each}{/snippet}

<div class="story" class:narrow={app.layout.narrow} data-staged={backdrop ? "" : undefined} style={look} style:--below={app.layout.narrow ? `${below}px` : null}>
	{#if backdrop}<div class="backdrop" aria-hidden="true"><Picture sha256={backdrop} /></div>{:else}<ArtSlot slot="margin" />{/if}
	<!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
	<div class="scroller" class:past={past && !quiet && !backdrop} bind:this={scroller} {onscroll} ontouchstart={() => (touched = true)} onscrollend={() => (touched = false)} onclick={e => quiet && !(e.target as Element).closest("button, a") && (quiet = false)}>
		<div class="sheet" data-part="sheet" {@attach follow}>
			{#if blocks.length}{#if headless}<ChapterHead {story} seq="0" title={t("chapters.opening")} number={1} at={beganAt(0)} place={timeline.events[0].place} fixed />{:else}{@render chapters(blocks[0].at)}{/if}{/if}
			<div class="messages" data-part="messages">
			{#each blocks as { seq, at: i, talk }, b (seq)}
				{@const event = timeline.events[i]}
				{#if b}{@render chapters(i)}{/if}
				{#if talk}
					{#if timeOf(b)}<TimeMark atMs={event.atMs} />{/if}
					<TalkLine {story} {talk} {seq} marked={marked === seq} />
				{:else if picked}
					{@const marks = picked}
					<label class="pick" class:on={marks.has(event.seq)}>
						<input type="checkbox" aria-label={t("story.pick")} checked={marks.has(event.seq)} onchange={e => (e.currentTarget.checked ? marks.add(event.seq) : marks.delete(event.seq))} />
						<div inert><Entry {event} mine={timeline.mine(event)} time={false} /></div>
					</label>
				{:else}
					<Entry {event} mine={timeline.mine(event)} time={timeOf(b)} number={measures.numberOf(event)} tokens={measures.tokensOf(event)} {now} marked={marked === event.seq} addition={timeline.addition?.seq === event.seq ? timeline.addition.text : null} items={menuOf(event)} nodes={timeline.nodesOf(event)} drawn={timeline.drawnFor(event)} translation={translated.get(`${event.seq}:${event.rev}`) ?? null} answer={answerTo(i)} onchoose={i === timeline.events.length - 1 && !timeline.writing && !reading ? text => void send(text) : null} bookmarks={bookmarks.filter(b => b.seq === event.seq)} editing={editing === event.seq} onedit={body => ((editing = null), void timeline.edit(event, body))} oncancel={() => (editing = null)} />
				{/if}
			{:else}
				{#if timeline.loaded && timeline.live === null}<p class="empty">{t("story.empty")}</p>{/if}
			{/each}
			{@render chapters(timeline.events.length)}
			{#if replies}{#key replies.rev}<Swipes storyId={story.id} event={replies} onselect={i => timeline.swipe(replies, i)} />{/key}{/if}
			{#if app.settings?.statusPlace === "inline" && timeline.events.length && !picked}<Status {story} inline />{/if}
			{#if timeline.live !== null}
				<Speaker person={writer} aria-label={t("story.writing")} aria-busy="true">
						{#if timeline.liveThought}<Thoughts text={timeline.liveThought} ms={null} />{/if}
						{#if timeline.liveNodes}<Rendered nodes={timeline.liveNodes} />{:else if timeline.live}<Markdown text={timeline.live} />{:else if !timeline.liveThought}<p class="waiting" data-part="writing" role="status"><span class="sr-only">{t("story.writing")}</span><i></i><i></i><i></i></p>{/if}
				</Speaker>
			{:else if timeline.stopped && !reading}
				{@const { status, error, text, thought, act } = timeline.stopped}
				<section class="stopped" role="group" aria-label={t("story.stopped")}>
					<span class="close"><IconButton icon="close" label={t("common.close")} onclick={() => timeline.dismiss()} /></span>
					{#if text || thought}<Speaker person={writer}>{#if thought}<Thoughts text={thought} ms={0} />{/if}{#if text}<Markdown text={stripTags(text, true)} />{/if}</Speaker>{/if}
					<p role="status">{status === "failed" ? `${t("story.failed")} ${explain(error)}` : t(status === "interrupted" ? "story.interrupted" : "story.stopped")}</p>
					<div>
						{#if text && timeline.stopped.keep}<Button onclick={() => timeline.keep()}>{t("story.keep")}</Button>{/if}
						<Button onclick={() => timeline.again()}>{t("story.again")}</Button>
						{#if text}<Button onclick={() => timeline.dismiss()}>{t("story.discard")}</Button>{/if}
					</div>
				</section>
			{/if}
			{#each reading ? [] : timeline.drafts as draft (draft.id)}
				<section class="stopped" role="group" aria-label={t("story.held")}>
					<span class="close"><IconButton icon="close" label={t("common.close")} onclick={() => timeline.hide(draft)} /></span>
					<Markdown text={stripTags(draft.content)} />
					<p>{t("story.heldBody")}</p>
					<div>
						{#each timeline.heldActions(draft) as action (action)}<Button onclick={() => timeline.resolve(draft, action)}>{t(heldLabel[action])}</Button>{/each}
					</div>
				</section>
			{/each}
			{#each reading ? [] : timeline.pending as waiting (waiting.requestId)}
				<section class="stopped" role="group" aria-label={t("compose.recovered")}>
					<p>{t("compose.recovered")}</p>
					<Markdown text={waiting.text} />
					<div>
						<Button onclick={() => timeline.takeDraft(waiting, true)}>{t("compose.recoveredUse")}</Button>
						<Button onclick={() => timeline.takeDraft(waiting, false)}>{t("story.discard")}</Button>
					</div>
				</section>
			{/each}
			</div>
		</div>
	</div>
	{#if scroller && !picked}
		<SelectionBar
			within={scroller}
			onbookmark={reader && !reading ? p => void app.marks.add(story.id, reader, p, p.text) : null}
			oncard={p => {
				const event = at(p);
				if (event) card = cardOf(event, p.text);
			}}
			oncopy={copy}
		/>
	{/if}
	{#if app.settings?.statusPlace === "sticker"}<StatusSticker {story} />{/if}
	{#if !atEnd}<div class="end"><IconButton icon="down" label={t("story.toEnd")} onclick={toEnd} /></div>{/if}
	{#if picked}
		<div class="picking" role="toolbar" aria-label={t("story.pickMany")}>
			<span>{t("story.picked", { count: String(picked.size) })}</span>
			<Button onclick={() => (picked = null)}>{t("common.cancel")}</Button>
			<Button look="danger" disabled={!picked.size} onclick={removePicked}>{t("stories.deleteConfirm")}</Button>
		</div>
	{:else if reading}
		<div class="picking"><span>{t("menu.read")}</span><Button onclick={() => app.reading.delete(story.id)}>{t("story.stopReading")}</Button></div>
	{:else}
		<div class="below" inert={quiet} {@attach tallAs}>{#if showMusic}<MusicMiniPlayer storyId={story.id} />{/if}<Composer {story} {timeline} {send} pickMany={() => (picked = new SvelteSet())} bind:target /></div>
	{/if}
</div>

{#if card}<CardDialog {story} {card} pictures={timeline.events.flatMap(attachmentsOf)} onclose={() => (card = null)} />{/if}
{#if naming}
	<NameDialog
		title={t(naming.kind === "branch" ? "entry.branch" : "entry.chapter")}
		label={t(naming.kind === "branch" ? "times.name" : "chapters.title")}
		value={naming.kind === "branch" ? t("stories.branchOf", { title: story.title }) : plain(naming.event.body).slice(0, 20).trim()}
		onsave={named}
		onclose={() => (naming = null)}
	/>
{/if}
{#if drawing}<DrawDialog {story} event={drawing} onclose={() => (drawing = null)} />{/if}
{#if recalling}<UsedMemories {story} event={recalling} onclose={() => (recalling = null)} />{/if}
{#if removing}
	{@const event = removing}
	<Dialog title={t("entry.deleteTitle")} onclose={() => (removing = null)}>
		<p class="empty">{t("entry.deleteBody")}</p>
		<div class="confirm"><Button onclick={() => (removing = null)}>{t("common.cancel")}</Button><Button look="danger" onclick={() => (void timeline.remove([event.seq]), (removing = null))}>{t("stories.deleteConfirm")}</Button></div>
	</Dialog>
{/if}

<style>
	.confirm {
		display: flex;
		justify-content: flex-end;
		gap: var(--space-8);
	}
	.story {
		--height-bar: calc(var(--space-32) + var(--space-8) + var(--safe-top));
		position: relative;
		display: flex;
		flex: 1;
		flex-direction: column;
		min-height: 0;
		background-color: var(--color-chat);
	}
	.scroller {
		position: relative;
		z-index: var(--layer-content);
		flex: 1;
		min-height: 0;
		overflow: hidden auto;
		/* The page keeps the place itself. */
		overflow-anchor: none;
		scroll-padding-top: var(--height-bar);
		scrollbar-width: thin;
		scrollbar-color: var(--color-line-strong) transparent;
	}
	.backdrop {
		position: absolute;
		inset: 0;
		background-color: var(--color-sunken);
	}
	.backdrop :global(img) {
		width: 100%;
		height: 100%;
		filter: var(--art-image-filter);
		object-fit: cover;
	}
	/* On a phone the field lies over the text, so that nothing moves when it leaves. */
	.narrow .below {
		position: absolute;
		z-index: var(--layer-bar);
		inset: auto 0 0;
		background-color: var(--color-chat);
		transition:
			translate var(--motion-panel) var(--ease-out),
			visibility 0s;
	}
	.narrow .scroller {
		padding-bottom: var(--below);
		scroll-padding-bottom: var(--below);
	}
	.narrow .end {
		bottom: var(--below);
	}
	.below[inert] {
		visibility: hidden;
		translate: 0 100%;
		transition-delay: 0s, var(--motion-panel);
	}
	.past {
		clip-path: inset(var(--height-bar) 0 0);
	}
	/* The head of the first chapter is as wide as the page. All else keeps to the column. */
	.sheet {
		display: flex;
		flex-direction: column;
		min-height: 100%;
	}
	.messages {
		display: flex;
		flex: 1;
		flex-direction: column;
		gap: var(--space-message);
		width: 100%;
		max-width: calc(var(--width-story) + var(--space-page) * 2);
		margin: 0 auto;
		padding: 0 var(--space-page) var(--space-24);
	}
	.messages:first-child {
		padding-top: calc(var(--height-bar) + var(--space-8));
	}
	.empty {
		margin: auto;
		color: var(--color-text-soft);
		text-align: center;
	}
	.waiting {
		display: inline-flex;
		align-items: center;
		gap: var(--space-4);
		min-height: var(--line-20);
	}
	.waiting i {
		width: var(--space-6);
		height: var(--space-6);
		border-radius: var(--radius-round);
		background-color: var(--color-text-faint);
		animation: write var(--motion-writing) var(--ease-in-out) infinite;
	}
	.waiting i:nth-of-type(2) {
		animation-delay: calc(var(--motion-writing) / 6);
	}
	.waiting i:nth-of-type(3) {
		animation-delay: calc(var(--motion-writing) / 3);
	}
	@keyframes write {
		40%,
		to {
			opacity: var(--opacity-disabled);
		}
	}
	.close {
		position: absolute;
		top: var(--space-4);
		right: var(--space-4);
	}
	.stopped {
		position: relative;
		display: flex;
		flex-direction: column;
		gap: var(--space-12);
		padding: var(--space-16) var(--space-48) var(--space-16) var(--space-16);
		border-radius: var(--radius-card);
		background-color: var(--color-card);
	}
	.stopped > p {
		color: var(--color-text-soft);
		font: var(--text-body);
	}
	.stopped > div:last-child {
		display: flex;
		flex-wrap: wrap;
		gap: var(--space-8);
	}
	.pick {
		display: flex;
		align-items: flex-start;
		gap: var(--space-12);
		padding: var(--space-8);
		border-radius: var(--radius-card);
		cursor: pointer;
	}
	.pick:hover {
		background-color: var(--color-card);
		--color-input: var(--color-input-card);
	}
	.pick.on {
		background: var(--color-danger-soft);
	}
	.pick input {
		width: 1.125rem;
		height: 1.125rem;
		margin: var(--space-4) 0 0;
		accent-color: var(--color-danger-text);
	}
	.pick div {
		flex: 1;
		min-width: 0;
	}
	.picking {
		display: flex;
		align-items: center;
		gap: var(--space-8);
		width: 100%;
		max-width: calc(var(--width-story) + 2 * var(--space-page));
		margin: 0 auto;
		padding: var(--space-10) var(--space-page) var(--space-16);
		font: var(--text-body);
	}
	.picking span {
		flex: 1;
	}
	.end {
		position: relative;
		height: 0;
		z-index: var(--layer-content);
		align-self: center;
	}
	.end :global(button) {
		position: absolute;
		bottom: var(--space-8);
		transform: translateX(-50%);
		background-color: var(--color-popover);
		box-shadow: var(--shadow-popover);
	}
	@media (max-width: 900px) {
		.end {
			align-self: flex-end;
		}
		.end :global(button) {
			right: var(--space-12);
			transform: none;
		}
	}
</style>
