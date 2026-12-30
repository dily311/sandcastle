<script lang="ts">
	import type { StoryRecordV1_Serialize as Story } from "$/lib/bindings";
	import { useApp } from "$/app/state.svelte";
	import type { Timeline } from "$/pages/story/timeline.svelte";
	import { t } from "$/i18n/index.svelte";
	import Button from "$/ui/Button.svelte";
	import Picture from "$/ui/Picture.svelte";
	import Backdrop from "../Backdrop.svelte";
	import GameHud from "../GameHud.svelte";
	import type { Player } from "../player.svelte";
	import { faceOf, type StageCharacter } from "./direction";
	import VnDialogueBox from "./VnDialogueBox.svelte";

	let { story, timeline, player, onleave = null }: { story: Story; timeline: Timeline; player: Player; onleave?: (() => void) | null } = $props();
	const app = useApp();
	/** Whoever spoke last stays while someone tells what happens. */
	let last = $state.raw<StageCharacter | null>(null);
	$effect(() => {
		const voice = player.beat?.voice;
		if (voice?.personId && voice.personId !== story.personaId) last = { personId: voice.personId, name: voice.name, expression: voice.mood, position: "center" };
	});
	const figures = $derived(
		(player.characters ?? (last && app.castOf(story.id).includes(last.personId) ? [last] : [])).flatMap(one => {
			const person = app.person(one.personId);
			const sha = person && faceOf(person, one.expression);
			return sha ? [{ ...one, sha }] : [];
		}),
	);
</script>

<div class="stage" data-staged data-part="game" data-transition={player.transition}>
	<Backdrop {story} sha256={player.backdrop} />
	{#if player.picture}
		<div class="cg">{#key player.picture}<Picture sha256={player.picture} storyId={story.id} channel="scene" />{/key}</div>
	{:else}
		<div class="figures" aria-hidden="true">
			{#each figures as one (one.personId)}<div class="figure {one.position}" class:quiet={player.beat?.voice?.personId !== one.personId}>{#key one.sha}<Picture sha256={one.sha} />{/key}</div>{/each}
		</div>
	{/if}
	<GameHud {story} {player}>{#if onleave}<Button onclick={onleave}>{t("game.toMap")}</Button>{/if}</GameHud>
	<VnDialogueBox {story} {timeline} {player} />
</div>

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
	.cg,
	.figures {
		position: absolute;
		inset: 0;
	}
	.cg :global(img),
	.figure :global(img) {
		width: 100%;
		height: 100%;
		filter: var(--art-image-filter);
		object-fit: contain;
		animation: appear var(--motion-panel) var(--ease-out);
	}
	[data-transition="cut"] :global(img) {
		animation: none;
	}
	.figure {
		position: absolute;
		bottom: 0;
		left: 50%;
		width: min(100%, var(--width-story));
		height: 88%;
		translate: -50% 0;
		transition: opacity var(--motion-panel) var(--ease-out);
	}
	.figure :global(img) {
		object-position: center bottom;
	}
	.left {
		left: 25%;
	}
	.right {
		left: 75%;
	}
	.quiet {
		opacity: var(--opacity-hover);
	}
	@keyframes appear {
		from {
			opacity: 0;
		}
	}
</style>
