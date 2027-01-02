<script lang="ts">
	import type { StoryRecordV1_Serialize as Story } from "$/lib/bindings";
	import { assetsOf } from "$/app/people";
	import { useApp } from "$/app/state.svelte";
	import { t } from "$/i18n/index.svelte";
	import type { Timeline } from "$/pages/story/timeline.svelte";
	import type { MenuItem } from "$/ui/Menu.svelte";
	import { opened } from "$/ui/overlays";
	import Backdrop from "../Backdrop.svelte";
	import type { Player } from "../player.svelte";
	import { faceOf } from "../vn/direction";
	import VnDialogueBox from "../vn/VnDialogueBox.svelte";
	import AnimatedMediaStage from "./AnimatedMediaStage.svelte";
	import { stageSetOf, type HitZone } from "./clip";
	import StageEditor from "./StageEditor.svelte";

	let { story, timeline, player }: { story: Story; timeline: Timeline; player: Player } = $props();
	const app = useApp();
	const REACTION_MS = 3000;
	const here = $derived(app.hereOf(story.id).flatMap(id => app.person(id) ?? []));
	let chosen = $state<string | null>(null);
	const person = $derived(here.find(p => p.id === chosen) ?? here.find(p => p.id === player.beat?.voice?.personId) ?? here[0]);
	const set = $derived(stageSetOf(person));
	const looks = $derived(person ? [...set.clips, ...assetsOf(person).expressions.filter(e => !set.clips.some(c => c.label === e.label))] : []);
	const named = (label: string | null | undefined) => (label ? looks.find(x => x.label.toLowerCase() === label.toLowerCase())?.blobSha256 : undefined);
	/** What a touch on this device shows for a moment. It is no part of the story. */
	let shown = $state.raw<{ look: string | null; line: string } | null>(null);
	let timer: ReturnType<typeof setTimeout> | undefined;
	const mood = $derived(player.beat?.voice && player.beat.voice.personId === person?.id ? player.beat.voice.mood : "");
	const picture = $derived(person ? (named(shown?.look) ?? named(mood) ?? named("idle") ?? set.clips[0]?.blobSha256 ?? faceOf(person, mood)) : null);
	let editing = $state(false);
	let capturing = $state(false);
	const speaking = $derived(app.speech.audible);

	function react(look: string | null, line = "") {
		clearTimeout(timer);
		shown = { look, line };
		timer = setTimeout(() => (shown = null), REACTION_MS);
	}
	$effect(() => () => clearTimeout(timer));
	const ontouch = (zone: HitZone) => react(zone.clip, zone.lines.length ? zone.lines[Math.floor(Math.random() * zone.lines.length)] : "");
	const more = $derived<MenuItem[]>([
		...(here.length > 1 ? [{ label: t("game.who"), icon: "person" as const, items: here.map(p => ({ label: p.name, checked: p.id === person?.id, run: () => void (chosen = p.id) })) }] : []),
		{ label: t("game.capture"), icon: "image", run: () => void (capturing = true) },
		...(person ? [{ label: t("game.stage"), icon: "edit" as const, run: () => void (editing = true) }] : []),
	]);
	/** Everything of the app goes out of the way, except a video that plays: that one has to stay in sight. */
	function capture(_: HTMLElement) {
		document.documentElement.toggleAttribute("data-quiet", true);
		const close = opened(() => (capturing = false));
		return () => {
			document.documentElement.removeAttribute("data-quiet");
			close();
		};
	}
</script>

<svelte:window onkeydown={e => e.key === "Escape" && (capturing = false)} />

<div class="stage" data-staged data-part="game">
	<Backdrop {story} sha256={player.backdrop} />
	<AnimatedMediaStage sha256={picture ?? null} zones={capturing ? [] : set.zones} {speaking} {ontouch} />
	{#if capturing}
		<button type="button" class="capture" aria-label={t("game.captureEnd")} onclick={() => (capturing = false)} {@attach capture}></button>
	{:else}
		{#if shown?.line}<p class="line" role="status">{shown.line}</p>{/if}
		<VnDialogueBox {story} {timeline} {player} {more} />
	{/if}
</div>

{#if editing && person}<StageEditor {person} onclose={() => (editing = false)} />{/if}

<style>
	.stage {
		position: relative;
		display: flex;
		flex: 1;
		flex-direction: column;
		justify-content: flex-end;
		min-height: 0;
		overflow: hidden;
		background-color: var(--color-sunken);
	}
	.capture {
		position: absolute;
		z-index: var(--layer-bar);
		inset: 0;
		border: 0;
		background: none;
	}
	.line {
		position: relative;
		z-index: var(--layer-content);
		align-self: center;
		max-width: min(calc(100% - var(--space-page) * 2), var(--width-dialog));
		margin: 0 0 var(--space-12);
		padding: var(--space-8) var(--space-16);
		border-radius: var(--radius-bubble);
		background-color: var(--color-popover);
		color: var(--color-text);
		font: var(--text-story);
	}
</style>
