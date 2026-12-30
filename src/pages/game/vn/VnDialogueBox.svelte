<script lang="ts">
	import type { StoryRecordV1_Serialize as Story } from "$/lib/bindings";
	import MusicMiniPlayer from "$/app/MusicMiniPlayer.svelte";
	import { bgmConfigOf } from "$/app/music";
	import { lookOf } from "$/app/people";
	import { lookStyle } from "$/app/side/look";
	import { useApp } from "$/app/state.svelte";
	import { t } from "$/i18n/index.svelte";
	import Composer from "$/pages/story/Composer.svelte";
	import Rendered from "$/pages/story/Rendered.svelte";
	import Swipes from "$/pages/story/Swipes.svelte";
	import TalkLine from "$/pages/story/TalkLine.svelte";
	import type { Timeline } from "$/pages/story/timeline.svelte";
	import Unsettled from "$/pages/story/Unsettled.svelte";
	import Icon from "$/ui/Icon.svelte";
	import IconButton from "$/ui/IconButton.svelte";
	import { hueOf } from "$/ui/seed";
	import type { Player } from "../player.svelte";
	import { createTyping } from "./typing.svelte";
	import VnBacklog from "./VnBacklog.svelte";

	/** The words of the moment. A press goes on, and at the end of the story the person answers here. */
	let { story, timeline, player }: { story: Story; timeline: Timeline; player: Player } = $props();
	const app = useApp();
	const LINES = 3;
	let target = $state<string | null>(null);
	let log = $state(false);
	let auto = $state(false);
	let measure = $state<HTMLElement>();
	const beat = $derived(player.beat);
	const name = $derived(beat?.voice?.name ?? "");
	const typing = createTyping(() => (beat?.kind === "words" ? beat.text : ""), () => `${player.event?.uid}:${beat?.at}`);
	const speech = $derived(app.settings?.media.speech.enabled ?? false);
	const playback = $derived(`${story.id}:vn:${player.event?.seq}:${beat?.at}`);
	const here = $derived([app.person(story.personaId), ...app.hereOf(story.id).map(id => app.person(id))].flatMap(p => p?.name ?? []));
	const open = $derived(player.atEnd && typing.done);

	const say = () => beat?.text && app.speech.say(playback, beat.text, beat.voice?.personId ?? null, { storyId: story.id, channel: "scene" });
	$effect(() => {
		if (speech && app.game.autoVoice && !log && player.opened && beat?.kind === "words" && beat.voice?.personId && beat.voice.personId !== story.personaId) void say();
	});
	$effect(() => () => app.speech.stop());

	/** What fits depends on the width, the letters, and the settings for text, so the page itself is asked. */
	function measured(element: HTMLElement) {
		if (typeof ResizeObserver === "undefined") return;
		const watch = new ResizeObserver(() => {
			const most = parseFloat(getComputedStyle(element).lineHeight) * LINES + 1;
			player.fits = text => {
				element.textContent = text;
				return element.scrollHeight <= most;
			};
		});
		watch.observe(element);
		return () => watch.disconnect();
	}
	function next() {
		if (!typing.done) typing.finish();
		else if (!player.next()) auto = false;
	}
	$effect(() => {
		if (!auto || log || !typing.done || player.atEnd || player.waiting) return;
		const rest = parseFloat(getComputedStyle(measure!).getPropertyValue("--motion-auto")) || 1600;
		const timer = setTimeout(() => player.next(), rest + (beat?.text.length ?? 0) * 40);
		return () => clearTimeout(timer);
	});
	function onkeydown(e: KeyboardEvent) {
		if ((e.target as Element).closest("input, textarea, select, button, a, [popover], dialog") || document.querySelector("dialog[open]")) return;
		if (e.key === "Enter" || e.key === " " || e.key === "ArrowRight") next();
		else if (e.key === "ArrowLeft") void player.back();
		else return;
		e.preventDefault();
	}
	const reply = $derived(open && !timeline.writing ? timeline.lastReply : null);
</script>

<svelte:window {onkeydown} />

<section class="box" data-region="popover" aria-label={t("game.words")} style={lookStyle(lookOf(story))}>
	<div class="head">
		{#if name}<b style:--character="var(--color-{hueOf(beat?.voice?.personId ?? name)}-text)">{name}{#if app.speech.audible && app.speech.speaking === playback}<Icon name="speaker" small />{/if}</b>{/if}
		<span class="tools">
			{#if speech && beat?.kind === "words" && beat.text}<IconButton icon="speaker" label={t(app.speech.speaking === playback ? "entry.quiet" : "entry.speak")} onclick={() => (app.speech.speaking === playback ? app.speech.stop() : void say())} />{/if}
			<IconButton icon="back" label={t("game.back")} onclick={() => player.back()} />
			<IconButton icon={auto ? "pause" : "play"} label={t("game.auto")} aria-pressed={auto} disabled={player.atEnd} onclick={() => (auto = !auto)} />
			<IconButton icon="next" label={t("game.skip")} disabled={player.atEnd} onclick={() => ((auto = false), player.toEnd())} />
			<IconButton icon="list" label={t("game.log")} onclick={() => (log = true)} />
		</span>
	</div>
	<p class="words measure" aria-hidden="true" bind:this={measure} {@attach measured}></p>
	<div class="read">
	{#if player.talk}
		<TalkLine {story} talk={player.talk} seq={player.talk.events[0].seq} />
		{#if !player.atEnd}<button type="button" class="on sc-press" onclick={next}>{t("game.next")}</button>{/if}
	{:else if beat?.kind === "card"}
		<div class="card"><Rendered nodes={beat.nodes} actorId={beat.voice?.personId ?? null} /></div>
		{#if !player.atEnd}<button type="button" class="on sc-press" onclick={next}>{t("game.next")}</button>{/if}
	{:else}
		<!-- The whole line is read out at once, however it is typed. -->
		<button type="button" class="words" aria-label={beat?.text || t("game.next")} onclick={next}><span aria-hidden="true">{typing.shown}</span>{#if typing.done && !player.atEnd && !player.waiting}<i aria-hidden="true"><Icon name="down" small /></i>{/if}</button>
	{/if}
	{#if player.waiting}<p class="waiting" role="status">{t("story.writing")}</p>{/if}
	<Unsettled {timeline} writer={player.writer} />
	{#if reply}{#key reply.rev}<Swipes storyId={story.id} event={reply} onselect={i => timeline.swipe(reply, i)} />{/key}{/if}
	</div>
	{#if open || timeline.writing}
		{#if open && player.choices.length}
			<div class="choices" role="group" aria-label={t("game.choices")}>{#each player.choices as choice (choice)}<button type="button" class="sc-press sc-edge" onclick={() => player.send(choice)}>{choice}</button>{/each}</div>
		{/if}
		{#if app.music.current || app.music.statusKind !== "idle" || bgmConfigOf(story).enabled}<MusicMiniPlayer storyId={story.id} />{/if}
		<p class="here">{t("game.here", { names: here.join(", ") })}</p>
		<Composer {story} {timeline} send={(text, attachments, literal) => player.send(text, attachments, literal, target)} bind:target />
	{/if}
</section>
{#if log}<VnBacklog {story} {timeline} {player} onclose={() => (log = false)} />{/if}

<style>
	.box {
		position: relative;
		z-index: var(--layer-content);
		display: flex;
		flex-direction: column;
		gap: var(--space-8);
		width: min(calc(100% - var(--space-page) * 2), var(--width-form));
		max-height: 75%;
		margin: 0 auto calc(var(--space-16) + var(--safe-bottom));
		padding: var(--space-12) var(--space-20);
		border-radius: var(--radius-dialog);
		box-shadow: var(--shadow-popover);
	}
	/* Only what is read scrolls, so that the lists of the field can open over it. */
	.read {
		display: flex;
		flex-direction: column;
		gap: var(--space-8);
		min-height: 0;
		overflow-y: auto;
	}
	.head {
		display: flex;
		align-items: center;
		min-height: var(--height-control);
	}
	b {
		display: inline-flex;
		align-items: center;
		gap: var(--space-6);
		color: var(--character);
		font: var(--text-body-strong);
	}
	.tools {
		display: flex;
		margin-right: calc(-1 * var(--bleed-icon));
		margin-left: auto;
	}
	.words {
		position: relative;
		width: 100%;
		min-height: calc(3lh);
		margin: 0;
		padding: 0;
		border: 0;
		background: none;
		color: var(--color-text);
		font: var(--text-story);
		text-align: left;
		white-space: pre-line;
		cursor: pointer;
	}
	.measure {
		position: absolute;
		inset: 0 var(--space-20) auto;
		width: auto;
		min-height: 0;
		visibility: hidden;
	}
	.words i {
		position: absolute;
		right: 0;
		bottom: 0;
		color: var(--color-text-soft);
	}
	.on {
		align-self: flex-end;
		min-height: var(--height-control);
		padding: 0 var(--space-12);
		border-radius: var(--radius-control);
		font: var(--text-body-medium);
	}
	.waiting,
	.here {
		margin: 0;
		color: var(--color-text-soft);
		font: var(--text-caption);
	}
	.choices {
		display: flex;
		flex-direction: column;
		gap: var(--space-8);
	}
	.choices button {
		min-height: var(--height-button);
		padding: var(--space-8) var(--space-16);
		border-radius: var(--radius-control);
		font: var(--text-body);
		text-align: left;
	}
	.box :global(.composer) {
		padding: 0;
	}
</style>
