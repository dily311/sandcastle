<script lang="ts">
	import { tick, untrack } from "svelte";
	import { SvelteMap, SvelteSet } from "svelte/reactivity";
	import type { EventRecordV1_Serialize as StoryEvent, StoryRecordV1_Serialize as Story } from "$/lib/bindings";
	import { lookOf } from "$/app/people";
	import { lookStyle } from "$/app/side/look";
	import { useApp } from "$/app/state.svelte";
	import { explain } from "$/i18n/errors";
	import type { Bookmark, MarkColor } from "$/app/marks.svelte";
	import { language, t } from "$/i18n/index.svelte";
	import { moment } from "$/ui/time";
	import NameDialog from "$/ui/NameDialog.svelte";
	import Button from "$/ui/Button.svelte";
	import type { MenuItem } from "$/ui/Menu.svelte";
	import { showError, showInfo } from "$/ui/notices.svelte";
	import { plain } from "$/app/side/moments";
	import Dialog from "$/ui/Dialog.svelte";
	import Icon from "$/ui/Icon.svelte";
	import IconButton from "$/ui/IconButton.svelte";
	import Markdown from "$/ui/Markdown.svelte";
	import CardDialog, { type CardText } from "./CardDialog.svelte";
	import ChapterHead from "./ChapterHead.svelte";
	import Composer from "./Composer.svelte";
	import DrawDialog from "./DrawDialog.svelte";
	import Entry from "./Entry.svelte";
	import { rangeOf, replaced, type Passage } from "./passages";
	import Petals from "./Petals.svelte";
	import Rendered from "./Rendered.svelte";
	import { keepPlace, placeOf } from "./places";
	import SelectionBar from "./SelectionBar.svelte";
	import Speaker from "./Speaker.svelte";
	import Swipes from "./Swipes.svelte";
	import UsedMemories from "./UsedMemories.svelte";
	import { attachmentsOf, createTimeline } from "./timeline.svelte";

	let { story }: { story: Story } = $props();
	const app = useApp();
	const timeline = createTimeline(app, untrack(() => story.id));
	/** Story time that passes between two entries before it is worth saying. */
	const GAP = 30 * 60_000;
	/** How close to the end still counts as reading the end. */
	const NEAR = 80;
	let scroller = $state<HTMLElement>();
	let atEnd = $state(true);
	let target = $state<string | null>(null);
	/** The entry someone asked to see, marked for a moment. */
	let marked = $state<string | null>(null);
	const look = $derived(lookOf(story));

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
		while (timeline.hasMore && timeline.events.length && BigInt(timeline.events[0].seq) > wanted) {
			const count = timeline.events.length;
			await timeline.older();
			if (timeline.events.length === count) break;
		}
		// What is not shown itself is at the next thing that is.
		const entry = timeline.events.find(e => BigInt(e.seq) >= wanted) ?? timeline.events.at(-1);
		if (!entry) return;
		atEnd = false;
		if (!quietly) marked = entry.seq;
		const talk = talks.get(entry.seq);
		if (talk && !unfolded(talk.first)) turn(talk.first);
		await tick();
		const element = scroller?.querySelector(`[data-seq="${entry.seq}"]`);
		element?.scrollIntoView?.({ block: quietly ? "start" : "center" });
		// A long entry may have the words out of sight.
		const passage = words && element && rangeOf(element, words)?.getBoundingClientRect?.();
		if (passage && scroller) scroller.scrollTop += passage.top - scroller.getBoundingClientRect().top - scroller.clientHeight / 2;
		setTimeout(() => marked === entry.seq && (marked = null), 2000);
	}

	/** What was said on the phone without a break is one row until it is unfolded. By every entry of it, the first one. */
	const talks = $derived.by(() => {
		const found = new Map<string, { first: string; count: number }>();
		let now: { first: string; count: number } | null = null;
		for (const e of timeline.events) {
			now = e.channel === "scene" || e.kind === "transition" ? null : (now ?? { first: e.seq, count: 0 });
			if (!now) continue;
			now.count++;
			found.set(e.seq, now);
		}
		return found;
	});
	/** Those that differ from how they start out: only what the story ends with is open. */
	const turned = new SvelteSet<string>();
	const latest = $derived(talks.get(timeline.events.at(-1)?.seq ?? "")?.first);
	const unfolded = (first: string) => (first === latest) !== turned.has(first);
	const turn = (first: string) => void (turned.delete(first) || turned.add(first));
	const toEnd = () => scroller?.scrollTo({ top: scroller.scrollHeight });
	async function onscroll() {
		if (!scroller) return;
		atEnd = scroller.scrollHeight - scroller.scrollTop - scroller.clientHeight < NEAR;
		remember();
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
	async function send(text: string, attachments: string[] = []) {
		atEnd = true;
		return timeline.send(text, target, attachments);
	}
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
			const [text] = await app.commands.translateV1({ texts: [event.body], language: null, refresh: false });
			translated.set(key, text);
		} catch (error) {
			showError(t("error.translate"), error);
		}
	}
	function toolsFor(event: StoryEvent): MenuItem[] {
		const key = `${event.seq}:${event.rev}`;
		return [
			...(media?.translation.enabled ? [{ label: t(translated.has(key) ? "entry.original" : "entry.translate"), icon: "translate" as const, always: true, run: () => translate(event) }] : []),
			...(media?.speech.enabled ? [{ label: t(app.speech.speaking === key ? "entry.quiet" : "entry.speak"), icon: "speaker" as const, run: () => (app.speech.speaking === key ? app.speech.stop() : void app.speech.say(key, translated.get(key) ?? event.body, event.actorId)) }] : []),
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
	const cardOf = (event: StoryEvent, text = event.body): CardText => ({ text, at: Number(event.atMs) });
	const gallery = $derived(timeline.events.flatMap(e => [...attachmentsOf(e), ...timeline.drawnFor(e).map(d => d.sha256)].map(sha256 => ({ sha256, name: moment(Number(e.atMs), language()) }))));
	const marking = $derived(
		reader && !reading
			? {
					find: (p: Passage) => bookmarks.find(b => b.seq === p.seq && b.text === p.text),
					add: (p: Passage) => app.marks.add(story.id, reader, p, p.text),
					color: (mark: Bookmark, color: MarkColor) => void app.marks.recolor(story.id, reader, mark, color),
					remove: (mark: Bookmark) => void app.marks.remove(story.id, reader, mark.id),
				}
			: null,
	);
	function fix(p: Passage, words: string) {
		const event = at(p);
		const body = event && replaced(event.body, p.text, p.nth, words);
		if (body) void timeline.edit(event, body);
		else showError(t("pick.lost"));
	}
	const at = (p: Passage) => timeline.events.find(e => e.seq === p.seq);
	function menuOf(event: StoryEvent): MenuItem[] {
		if (reading) return [{ label: t("entry.copy"), icon: "copy", always: true, run: () => copy(event.body) }, { label: t("entry.card"), icon: "card", run: () => (card = cardOf(event)) }, ...toolsFor(event)];
		const kept = bookmarks.find(b => b.seq === event.seq && !b.text);
		return [
			{ label: t("entry.copy"), icon: "copy", always: true, run: () => copy(event.body) },
			{ label: t("entry.edit"), icon: "edit", always: true, disabled: timeline.writing, run: () => (editing = event.seq) },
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
			await app.commands.chapterSplitV1({ storyId: story.id, afterSeq: timeline.events[i - 1]?.seq ?? "0", title: name, audienceIds });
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
	const timeOf = (i: number) => {
		const at = Number(timeline.events[i].atMs);
		return i === 0 ? !timeline.hasMore : Math.abs(at - Number(timeline.events[i - 1].atMs)) >= GAP;
	};
	const writer = $derived(app.telling(story.id).view === "characters" ? app.person(target ?? app.castOf(story.id)[0] ?? null) : undefined);
</script>

{#snippet chapters(i: number)}{#each timeline.chaptersAt(i) as chapter (chapter.seq)}<ChapterHead {story} {...chapter} at={timeline.events[i]} fixed={reading || picked !== null} />{/each}{/snippet}
{#snippet tries()}{#if replies}{#key replies.rev}<Swipes storyId={story.id} event={replies} onselect={i => timeline.swipe(replies, i)} />{/key}{/if}{/snippet}

<div class="story" style={lookStyle(look)} data-style={look.style}>
	{#if look.petals}<Petals />{/if}
	<div class="scroller" bind:this={scroller} {onscroll}>
		<article {@attach follow}>
			{#each timeline.events as event, i (event.seq)}
				{@const talk = talks.get(event.seq)}
				{@render chapters(i)}
				{#if talk?.first === event.seq && !picked}
					<button type="button" class="talks" data-seq={unfolded(event.seq) ? undefined : event.seq} aria-expanded={unfolded(event.seq)} onclick={() => turn(event.seq)}><Icon name="phone" small />{t("story.phoneTalks", { count: String(talk.count) })}<Icon name="down" small /></button>
				{/if}
				{#if picked}
					{@const marks = picked}
					<label class="pick" class:on={marks.has(event.seq)}>
						<input type="checkbox" aria-label={t("story.pick")} checked={marks.has(event.seq)} onchange={e => (e.currentTarget.checked ? marks.add(event.seq) : marks.delete(event.seq))} />
						<div inert><Entry {event} mine={timeline.mine(event)} time={false} /></div>
					</label>
				{:else if !talk || unfolded(talk.first)}
					<Entry {event} mine={timeline.mine(event)} time={timeOf(i) && !timeline.chaptersAt(i).length} number={timeline.numberOf(event)} took={timeline.tookFor(event)} {gallery} tries={replies?.seq === event.seq ? tries : undefined} marked={marked === event.seq} addition={timeline.addition?.seq === event.seq ? timeline.addition.text : null} items={menuOf(event)} nodes={timeline.nodesOf(event)} drawn={timeline.drawnFor(event)} translation={translated.get(`${event.seq}:${event.rev}`) ?? null} answer={answerTo(i)} onchoose={i === timeline.events.length - 1 && !timeline.writing && !reading ? text => void send(text) : null} bookmarks={bookmarks.filter(b => b.seq === event.seq)} editing={editing === event.seq} onedit={body => ((editing = null), void timeline.edit(event, body))} oncancel={() => (editing = null)} />
				{/if}
			{:else}
				{#if timeline.loaded && timeline.live === null}<p class="empty">{t("story.empty")}</p>{/if}
			{/each}
			{@render chapters(timeline.events.length)}
			{#if timeline.live !== null}
				<section aria-label={t("story.writing")} aria-busy="true">
					<Speaker person={writer}>
						{#if timeline.liveNodes}<Rendered nodes={timeline.liveNodes} />{:else if timeline.live}<Markdown text={timeline.live} />{:else}<p class="waiting" role="status">{t("story.writing")}</p>{/if}
					</Speaker>
				</section>
			{:else if timeline.stopped && !reading}
				{@const { status, error, text } = timeline.stopped}
				<section class="stopped" role="group" aria-label={t("story.stopped")}>
					<span class="close"><IconButton icon="close" label={t("common.close")} onclick={() => timeline.dismiss()} /></span>
					{#if text}<Speaker person={writer}><Markdown {text} /></Speaker>{/if}
					<p role="status">{status === "failed" ? `${t("story.failed")} ${explain(error)}` : t(status === "interrupted" ? "story.interrupted" : "story.stopped")}</p>
					<div>
						{#if text}<Button onclick={() => timeline.keep(target)}>{t("story.keep")}</Button>{/if}
						<Button onclick={() => send("")}>{t("story.again")}</Button>
						{#if text}<Button onclick={() => timeline.dismiss()}>{t("story.discard")}</Button>{/if}
					</div>
				</section>
			{/if}
			{#each reading ? [] : timeline.drafts as draft (draft.id)}
				<section class="stopped" role="group" aria-label={t("story.held")}>
					<span class="close"><IconButton icon="close" label={t("common.close")} onclick={() => timeline.hide(draft)} /></span>
					<Markdown text={draft.content} />
					<p>{t("story.heldBody")}</p>
					<div>
						<Button onclick={() => timeline.resolve(draft, true)}>{t("story.useHeld")}</Button>
						<Button onclick={() => timeline.resolve(draft, false)}>{t("story.discard")}</Button>
					</div>
				</section>
			{/each}
		</article>
	</div>
	{#if scroller && !picked}
		<SelectionBar
			within={scroller}
			marks={marking}
			onfix={reading || timeline.writing ? null : fix}
			oncard={p => {
				const event = at(p);
				if (event) card = cardOf(event, p.text);
			}}
			oncopy={copy}
		/>
	{/if}
	{#if !atEnd}<div class="end"><IconButton icon="down" label={t("story.toEnd")} onclick={toEnd} /></div>{/if}
	{#if picked}
		<div class="picking" role="toolbar" aria-label={t("story.pickMany")}>
			<span>{t("story.picked", { count: String(picked.size) })}</span>
			<Button onclick={() => (picked = null)}>{t("common.cancel")}</Button>
			<Button look="danger" disabled={!picked.size} onclick={removePicked}>{t("stories.deleteConfirm")}</Button>
		</div>
	{:else if !reading}
		<Composer {story} {timeline} {send} pickMany={() => (picked = new SvelteSet())} bind:target />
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
		gap: var(--space-2);
	}
	.story {
		position: relative;
		display: flex;
		flex: 1;
		flex-direction: column;
		min-height: 0;
		background: var(--bg-chat);
	}
	.story[data-style="messenger"],
	.story[data-style="bubble"] {
		--speaker-face: 2.375rem;
	}
	.story[data-style="messenger"] {
		--line-face: 2.375rem;
	}
	.scroller {
		position: relative;
		flex: 1;
		min-height: 0;
		overflow-y: auto;
		/* The page keeps the place itself. */
		overflow-anchor: none;
	}
	article {
		display: flex;
		flex-direction: column;
		gap: var(--message-gap);
		max-width: calc(var(--narrative-max-width) + 2 * var(--page-side));
		min-height: 100%;
		margin: 0 auto;
		padding: var(--space-8) var(--page-side) var(--space-8);
	}
	.talks {
		display: flex;
		align-items: center;
		align-self: flex-start;
		gap: var(--icon-gap);
		height: var(--control-height-sm);
		padding: 0 var(--space-3);
		border: 0;
		border-radius: var(--radius-pill);
		background: var(--bg-sunken);
		font-size: var(--fs-caption);
		font-weight: var(--fw-medium);
	}
	.talks:hover {
		background: var(--bg-hover);
	}
	.talks > :global(svg:last-child) {
		transition: transform var(--motion-fast);
	}
	.talks[aria-expanded="false"] > :global(svg:last-child) {
		transform: rotate(-90deg);
	}
	.empty {
		margin: auto;
		color: var(--text-secondary);
		text-align: center;
	}
	.waiting {
		color: var(--text-secondary);
		animation: breathe 1.6s ease-in-out infinite;
	}
	@keyframes breathe {
		50% {
			opacity: 0.4;
		}
	}
	.close {
		position: absolute;
		top: 0.25rem;
		right: 0.25rem;
	}
	.stopped {
		position: relative;
		display: flex;
		flex-direction: column;
		gap: var(--space-3);
		padding: var(--space-4) var(--space-10) var(--space-4) var(--space-4);
		border-radius: var(--radius-md);
		background: var(--bg-hover);
		/* Buttons and quotes stand out from the card. */
		--bg-sunken: var(--bg-main);
	}
	.stopped > p {
		color: var(--text-secondary);
		font-size: var(--fs-secondary);
	}
	.stopped > div:last-child {
		display: flex;
		flex-wrap: wrap;
		gap: var(--space-2);
	}
	.pick {
		display: flex;
		align-items: flex-start;
		gap: var(--space-3);
		padding: var(--space-2);
		border-radius: var(--radius-md);
		cursor: pointer;
	}
	.pick:hover {
		background: var(--bg-sunken);
	}
	.pick.on {
		background: var(--danger-soft);
	}
	.pick input {
		width: 1.125rem;
		height: 1.125rem;
		margin: 0.25rem 0 0;
		accent-color: var(--danger);
	}
	.pick div {
		flex: 1;
		min-width: 0;
	}
	.picking {
		display: flex;
		align-items: center;
		gap: var(--space-2);
		width: 100%;
		max-width: calc(var(--narrative-max-width) + 2 * var(--page-side));
		margin: 0 auto;
		padding: var(--space-3) var(--page-side) var(--space-4);
		font-size: var(--fs-secondary);
	}
	.picking span {
		flex: 1;
	}
	.end {
		position: relative;
		height: 0;
		align-self: center;
	}
	.end :global(button) {
		position: absolute;
		bottom: var(--space-2);
		transform: translateX(-50%);
		background: var(--bg-raised);
		box-shadow: var(--shadow-popover);
	}
	@media (max-width: 900px) {
		.end {
			align-self: flex-end;
		}
		.end :global(button) {
			right: var(--space-3);
			transform: none;
		}
		article {
			padding-block: var(--space-4);
		}
	}
</style>
