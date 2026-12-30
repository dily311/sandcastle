<script lang="ts">
	import type { StoryRecordV1_Serialize as Story } from "$/lib/bindings";
	import { assetsOf } from "$/app/people";
	import { useApp } from "$/app/state.svelte";
	import { t } from "$/i18n/index.svelte";
	import type { Timeline } from "$/pages/story/timeline.svelte";
	import Button from "$/ui/Button.svelte";
	import Dialog from "$/ui/Dialog.svelte";
	import Icon from "$/ui/Icon.svelte";
	import IconButton from "$/ui/IconButton.svelte";
	import { opened } from "$/ui/overlays";
	import Select from "$/ui/Select.svelte";
	import TextField from "$/ui/TextField.svelte";
	import Backdrop from "../Backdrop.svelte";
	import GameHud from "../GameHud.svelte";
	import GiftDialog from "../GiftDialog.svelte";
	import PlacesDialog from "../map/PlacesDialog.svelte";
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
	/** What a touch or a pick on this device shows for a moment. It is no part of the story. */
	let shown = $state.raw<{ look: string | null; line: string } | null>(null);
	let timer: ReturnType<typeof setTimeout> | undefined;
	const mood = $derived(player.beat?.voice && player.beat.voice.personId === person?.id ? player.beat.voice.mood : "");
	const picture = $derived(person ? (named(shown?.look) ?? named(mood) ?? named("idle") ?? set.clips[0]?.blobSha256 ?? faceOf(person, mood)) : null);
	let open = $state<"looks" | "act" | "gift" | "places" | "edit" | null>(null);
	let talking = $state(true);
	let capturing = $state(false);
	let action = $state("");
	const speaking = $derived(app.speech.audible);

	function react(look: string | null, line = "") {
		clearTimeout(timer);
		shown = { look, line };
		timer = setTimeout(() => (shown = null), REACTION_MS);
	}
	$effect(() => () => clearTimeout(timer));
	const ontouch = (zone: HitZone) => react(zone.clip, zone.lines.length ? zone.lines[Math.floor(Math.random() * zone.lines.length)] : "");
	async function act() {
		const words = action.trim();
		if (!words) return;
		open = null;
		talking = true;
		if (await player.send(words)) action = "";
	}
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
		<GameHud {story} {player}>
			{#if here.length > 1}<span class="who"><Select label={t("game.who")} value={person?.id ?? ""} options={here.map(p => ({ value: p.id, label: p.name }))} onchange={id => (chosen = id)} /></span>{/if}
			<span class="ground"><IconButton icon="image" label={t("game.capture")} onclick={() => (capturing = true)} />{#if person}<IconButton icon="edit" label={t("game.stage")} onclick={() => (open = "edit")} />{/if}</span>
		</GameHud>
		{#if shown?.line}<p class="line" role="status">{shown.line}</p>{/if}
		{#if talking}<VnDialogueBox {story} {timeline} {player} />{/if}
		<nav aria-label={t("game.dock")}>
			<button type="button" class="sc-press" aria-pressed={talking} onclick={() => (talking = !talking)}><Icon name="chat" />{t("game.talk")}</button>
			<button type="button" class="sc-press" disabled={!looks.length} onclick={() => (open = "looks")}><Icon name="smile" />{t("game.looks")}</button>
			<button type="button" class="sc-press" disabled={timeline.writing} onclick={() => (open = "act")}><Icon name="bolt" />{t("game.act")}</button>
			<button type="button" class="sc-press" disabled={timeline.writing} onclick={() => (open = "gift")}><Icon name="bag" />{t("game.gift")}</button>
			<button type="button" class="sc-press" disabled={timeline.writing} onclick={() => (open = "places")}><Icon name="map" />{t("game.move")}</button>
		</nav>
	{/if}
</div>

{#if open === "looks"}
	<Dialog title={t("game.looks")} onclose={() => (open = null)}>
		<div class="looks">{#each looks as look (look.label)}<Button onclick={() => ((open = null), react(look.label))}>{look.label}</Button>{/each}</div>
	</Dialog>
{:else if open === "act"}
	<Dialog title={t("game.act")} onclose={() => (open = null)}>
		<form onsubmit={e => (e.preventDefault(), void act())}>
			<TextField label={t("game.actLabel")} bind:value={action} />
			<div class="end"><Button look="primary" type="submit" disabled={!action.trim()}>{t("story.send")}</Button></div>
		</form>
	</Dialog>
{:else if open === "gift"}<GiftDialog {story} {timeline} {player} onclose={() => (open = null)} />
{:else if open === "places"}<PlacesDialog {story} {timeline} {player} onclose={() => (open = null)} />
{:else if open === "edit" && person}<StageEditor {person} onclose={() => (open = null)} />{/if}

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
	.stage :global(.box) {
		margin-bottom: var(--space-8);
	}
	.capture {
		position: absolute;
		z-index: var(--layer-bar);
		inset: 0;
		border: 0;
		background: none;
	}
	.ground {
		display: inline-flex;
		border-radius: var(--radius-control);
		background-color: var(--color-popover);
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
	nav {
		position: relative;
		z-index: var(--layer-content);
		display: flex;
		justify-content: center;
		gap: var(--space-8);
		padding: 0 var(--space-page) calc(var(--space-12) + var(--safe-bottom));
	}
	nav button {
		--press-rest: var(--color-popover);
		display: grid;
		place-items: center;
		align-content: center;
		gap: var(--space-2);
		width: var(--size-app);
		height: var(--size-app);
		border-radius: var(--radius-round);
		font: var(--text-caption);
	}
	nav button[aria-pressed="true"] {
		--press-rest: var(--color-selected);
		--press-ink: var(--color-on-selected);
	}
	.looks,
	.end {
		display: flex;
		flex-wrap: wrap;
		gap: var(--space-8);
	}
	.end {
		justify-content: flex-end;
		margin-top: var(--space-16);
	}
</style>
