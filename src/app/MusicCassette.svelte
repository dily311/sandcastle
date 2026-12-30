<script lang="ts">
	import { t } from "$/i18n/index.svelte";
	import AlbumArt from "$/ui/AlbumArt.svelte";
	import IconButton from "$/ui/IconButton.svelte";
	import Popover from "$/ui/Popover.svelte";
	import { createMusicFace } from "./musicFace.svelte";
	import MusicPlayerPopover from "./MusicPlayerPopover.svelte";
	import { useApp } from "./state.svelte";

	/** The player of a desktop, a cassette at the foot of the sidebar. Its tape goes from one reel to the other as the song goes on. */
	const app = useApp();
	const { music, router } = app;
	const face = createMusicFace(app, () => (router.page.page === "story" ? router.page.id : undefined));
	const FULL = 17;
	const EMPTY = 9;
	const gone = $derived(music.duration ? Math.min(1, music.currentTime / music.duration) : 0);
	const reels = $derived([
		{ x: 34, tape: FULL - (FULL - EMPTY) * gone },
		{ x: 86, tape: EMPTY + (FULL - EMPTY) * gone },
	]);
	const teeth = [0, 60, 120, 180, 240, 300];
</script>

{#snippet label()}
	<AlbumArt of={face.current?.source ?? null} />
	<span class="words"><b>{face.title}</b>{#if face.subtitle}<small>{face.subtitle}</small>{/if}</span>
{/snippet}

{#if face.shown}
	<section class="cassette" class:playing={face.playing} class:waits={face.waits} data-part="inverse" data-music-control aria-label={t("music.player")}>
		<i class="screw"></i><i class="screw"></i>
		<div class="label"><Popover label={face.label} role="dialog" changes button={label}>{#snippet children(close)}<MusicPlayerPopover {close} />{/snippet}</Popover></div>
		<svg viewBox="0 0 120 40" aria-hidden="true">
			<rect class="window" x="8" y="1" width="104" height="38" rx="6" />
			<line class="tape" x1="34" y1="37" x2="86" y2="37" />
			{#each reels as { x, tape } (x)}
				<circle class="wound" cx={x} cy="20" r={tape} />
				<g class="hub">
					<circle cx={x} cy="20" r="6.5" />
					{#each teeth as at (at)}<rect x={x - 0.8} y="14.5" width="1.6" height="3" transform="rotate({at} {x} 20)" />{/each}
				</g>
			{/each}
		</svg>
		<div class="keys">
			<IconButton icon="prevTrack" label={t("music.previous")} disabled={music.queue.length < 2} onclick={() => music.previous()} />
			<IconButton icon={face.playing ? "pause" : "play"} label={t(face.playing ? "music.pause" : "music.play")} disabled={!face.current} onclick={music.toggle} />
			<IconButton icon="nextTrack" label={t("music.next")} disabled={music.queue.length < 2} onclick={() => music.next()} />
		</div>
		<i class="screw"></i><i class="screw"></i>
	</section>
{/if}

<style>
	.cassette {
		position: relative;
		z-index: var(--layer-content);
		display: flex;
		flex: none;
		flex-direction: column;
		gap: var(--space-8);
		max-width: var(--width-options);
		margin: 0 var(--space-10) var(--space-10);
		padding: var(--space-16) var(--space-16) var(--space-4);
		border-radius: var(--radius-card);
		background-color: var(--color-inverse);
		color: var(--color-on-inverse);
	}
	.screw {
		position: absolute;
		top: var(--space-6);
		left: var(--space-6);
		width: var(--space-4);
		height: var(--space-4);
		border-radius: var(--radius-round);
		background-color: var(--color-on-inverse);
		opacity: var(--opacity-disabled);
	}
	.screw:nth-of-type(even) {
		right: var(--space-6);
		left: auto;
	}
	.screw:nth-of-type(n + 3) {
		top: auto;
		bottom: var(--space-6);
	}
	/* The paper on it, with a stripe in the color of the theme. */
	.label {
		overflow: hidden;
		border-bottom: var(--space-6) solid var(--color-accent);
		border-radius: var(--radius-small);
		background-color: var(--color-popover);
		color: var(--color-text);
	}
	.label > :global(button) {
		min-height: 0;
		padding: var(--space-6);
		border-radius: 0;
		background-color: transparent;
		box-shadow: none;
		color: inherit;
	}
	.words {
		display: flex;
		flex: 1;
		flex-direction: column;
		min-width: 0;
		text-align: left;
	}
	b,
	small {
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
	}
	b {
		font: var(--text-body-medium);
	}
	small {
		font: var(--text-caption);
	}
	svg {
		display: block;
		width: 100%;
	}
	.window {
		fill: var(--color-on-inverse);
		opacity: var(--opacity-disabled);
	}
	.tape {
		stroke: var(--color-inverse);
	}
	.wound {
		fill: var(--color-inverse);
	}
	.hub circle {
		fill: var(--color-on-inverse);
	}
	.hub rect {
		fill: var(--color-inverse);
	}
	.hub {
		transform-box: fill-box;
		transform-origin: center;
		animation: turn var(--motion-reel) linear infinite paused;
	}
	.playing .hub {
		animation-play-state: running;
	}
	@keyframes turn {
		to {
			rotate: -360deg;
		}
	}
	/* The foot, where the head of a player would reach in. */
	.keys {
		--color-text-soft: var(--color-on-inverse);
		--color-hover: color-mix(in srgb, var(--color-on-inverse) var(--mix-press), transparent);
		--color-pressed: color-mix(in srgb, var(--color-on-inverse) var(--mix-pressed), transparent);
		display: flex;
		align-items: center;
		justify-content: center;
		gap: var(--space-8);
		margin: 0 var(--space-20);
		border-top: var(--stroke-thin) solid color-mix(in srgb, var(--color-on-inverse) var(--mix-pressed), transparent);
	}
	.keys > :global(button:disabled) {
		opacity: var(--opacity-disabled);
	}
	/* Something waits for the person: a small mark on the paper. */
	.waits .label {
		position: relative;
	}
	.waits .label::after {
		position: absolute;
		top: var(--space-6);
		right: var(--space-6);
		width: var(--size-point-used);
		height: var(--size-point-used);
		border-radius: var(--radius-round);
		background-color: var(--color-accent);
		content: "";
		pointer-events: none;
	}
</style>
