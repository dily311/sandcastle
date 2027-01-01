<script lang="ts">
	import { t } from "$/i18n/index.svelte";
	import AlbumArt from "$/ui/AlbumArt.svelte";
	import IconButton from "$/ui/IconButton.svelte";
	import Popover from "$/ui/Popover.svelte";
	import Menu from "$/ui/Menu.svelte";
	import { musicWidgetMenuItems } from "./musicWidgetHost.svelte";
	import MusicPlayerPopover from "./MusicPlayerPopover.svelte";
	import { createMusicFace } from "./musicFace.svelte";
	import { useApp } from "./state.svelte";

	/** The player of a phone. A desktop has `MusicStatus`. */
	let { storyId }: { storyId?: string } = $props();
	const app = useApp();
	const { music, layout } = app;
	const face = createMusicFace(app, () => storyId);
	let widgetMenu = $state<Menu>();
</script>

{#snippet words()}
	<AlbumArt of={music.pictureOf(face.current)} />
	<span class="meta">
		<span class="title">{face.title}</span>
		{#if face.subtitle}<span class="artist">{face.subtitle}</span>{/if}
	</span>
{/snippet}

{#if face.shown && layout.narrow}
<div class="wrap">
	<div class="bar" role="presentation" class:asks={face.waits} data-music-control oncontextmenu={e => widgetMenu?.onContext(e)} onkeydown={e => widgetMenu?.onContextKey(e)}>
		<Popover label={face.label} role="dialog" changes pinned={layout.player.pinned} fit button={words}>{#snippet children(close)}<MusicPlayerPopover {close} />{/snippet}</Popover>
		<IconButton icon={face.playing ? "pause" : "play"} label={t(face.playing ? "music.pause" : "music.play")} disabled={!face.current && !music.manualQueue.length} onclick={music.toggleManual} />
		<Menu bind:this={widgetMenu} unseen label={t("music.widget")} items={musicWidgetMenuItems(app)} />
	</div>
</div>
{/if}

<style>
	.wrap {
		position: relative;
		z-index: var(--layer-content);
		flex-shrink: 0;
		width: 100%;
		max-width: calc(var(--width-story) + var(--space-page) * 2);
		margin: 0 auto;
		padding: var(--space-8) var(--space-page) 0;
	}
	.bar {
		position: relative;
		display: flex;
		align-items: center;
		gap: var(--space-4);
		min-height: var(--height-button);
		padding: var(--space-4);
		border-radius: var(--radius-card);
		background-color: var(--color-input);
	}
	.bar > :global(.wide) {
		flex: 1;
		min-width: 0;
		min-height: var(--height-control);
		padding: 0 var(--space-4);
		border-radius: var(--radius-control);
		background-color: transparent;
	}
	/* What is pressed is one surface, also under the pointer. */
	.bar > :global(.wide > .art) {
		background-color: transparent;
	}
	.meta {
		display: flex;
		flex: 1;
		flex-direction: column;
		min-width: 0;
		overflow: hidden;
		text-align: left;
	}
	.title {
		overflow: hidden;
		color: var(--color-text);
		font: var(--text-body-medium);
		text-overflow: ellipsis;
		white-space: nowrap;
	}
	.artist {
		overflow: hidden;
		color: var(--color-text-soft);
		font: var(--text-caption);
		text-overflow: ellipsis;
		white-space: nowrap;
	}
	.bar > :global(button:last-child) {
		--press-ink: var(--color-text);
	}
	/* Something waits for the person: a small mark beside the title. */
	.asks::before {
		content: "";
		flex-shrink: 0;
		width: var(--size-point-used);
		height: var(--size-point-used);
		border-radius: var(--radius-round);
		background-color: var(--color-accent);
		pointer-events: none;
	}
</style>
