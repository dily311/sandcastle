<script lang="ts">
	import { tick, untrack } from "svelte";
	import { SvelteSet } from "svelte/reactivity";
	import type { StoryRecordV1_Serialize as Story } from "$/lib/bindings";
	import { lookOf } from "$/app/people";
	import { lookStyle } from "$/app/side/look";
	import { useApp } from "$/app/state.svelte";
	import { explain } from "$/i18n/errors";
	import { t } from "$/i18n/index.svelte";
	import Button from "$/ui/Button.svelte";
	import IconButton from "$/ui/IconButton.svelte";
	import Markdown from "$/ui/Markdown.svelte";
	import Composer from "./Composer.svelte";
	import Entry from "./Entry.svelte";
	import Speaker from "./Speaker.svelte";
	import Swipes from "./Swipes.svelte";
	import { createTimeline } from "./timeline.svelte";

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
	const look = $derived(lookStyle(lookOf(story)));

	$effect(() => {
		const sought = app.sought;
		if (sought?.story === story.id && timeline.loaded) untrack(() => void find(sought.seq));
	});
	async function find(seq: string) {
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
		marked = entry.seq;
		await tick();
		scroller?.querySelector(`[data-seq="${entry.seq}"]`)?.scrollIntoView?.({ block: "center" });
		setTimeout(() => marked === entry.seq && (marked = null), 2000);
	}

	const toEnd = () => scroller?.scrollTo({ top: scroller.scrollHeight });
	async function onscroll() {
		if (!scroller) return;
		atEnd = scroller.scrollHeight - scroller.scrollTop - scroller.clientHeight < NEAR;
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
	const replies = $derived(!reading && !picked && !timeline.writing ? timeline.lastReply : null);
	const timeOf = (i: number) => {
		const at = Number(timeline.events[i].atMs);
		return i === 0 ? !timeline.hasMore : Math.abs(at - Number(timeline.events[i - 1].atMs)) >= GAP;
	};
	const writer = $derived(app.telling(story.id).view === "characters" ? app.person(target ?? app.castOf(story.id)[0] ?? null) : undefined);
</script>

{#snippet chapters(i: number)}{#each timeline.chaptersAt(i) as chapter (chapter.seq)}<h2>{chapter.title}</h2>{/each}{/snippet}

<div class="story" style={look}>
	<div class="scroller" bind:this={scroller} {onscroll}>
		<article {@attach follow}>
			{#each timeline.events as event, i (event.seq)}
				{@render chapters(i)}
				{#if picked}
					{@const marks = picked}
					<label class="pick" class:on={marks.has(event.seq)}>
						<input type="checkbox" aria-label={t("story.pick")} checked={marks.has(event.seq)} onchange={e => (e.currentTarget.checked ? marks.add(event.seq) : marks.delete(event.seq))} />
						<div inert><Entry {event} mine={timeline.mine(event)} time={false} /></div>
					</label>
				{:else}
					<Entry {event} mine={timeline.mine(event)} time={timeOf(i)} marked={marked === event.seq} addition={timeline.addition?.seq === event.seq ? timeline.addition.text : null} />
				{/if}
			{:else}
				{#if timeline.loaded && timeline.live === null}<p class="empty">{t("story.empty")}</p>{/if}
			{/each}
			{@render chapters(timeline.events.length)}
			{#if replies}{#key replies.rev}<Swipes storyId={story.id} event={replies} onselect={i => timeline.swipe(replies, i)} />{/key}{/if}
			{#if timeline.live !== null}
				<section aria-label={t("story.writing")} aria-busy="true">
					<Speaker person={writer}>
						{#if timeline.live}<Markdown text={timeline.live} />{:else}<p class="waiting" role="status">{t("story.writing")}</p>{/if}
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

<style>
	.story {
		position: relative;
		display: flex;
		flex: 1;
		flex-direction: column;
		min-height: 0;
	}
	.scroller {
		flex: 1;
		min-height: 0;
		overflow-y: auto;
		/* The page keeps the place itself. */
		overflow-anchor: none;
	}
	article {
		display: flex;
		flex-direction: column;
		gap: var(--space-5);
		max-width: calc(var(--narrative-max-width) + 2 * var(--space-5));
		min-height: 100%;
		margin: 0 auto;
		padding: var(--space-4) var(--space-5) var(--space-6);
	}
	h2 {
		padding: var(--space-5) 0 var(--space-2);
		font-size: var(--fs-section-heading);
		font-weight: var(--fw-heavy);
		text-align: center;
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
		max-width: calc(var(--narrative-max-width) + 2 * var(--space-5));
		margin: 0 auto;
		padding: var(--space-3) var(--space-5) var(--space-4);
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
		background: var(--bg-main);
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
			padding: var(--space-2) var(--space-4) var(--space-4);
		}
	}
</style>
