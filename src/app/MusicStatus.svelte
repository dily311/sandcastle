<script lang="ts">
	import Icon from "$/ui/Icon.svelte";
	import Popover from "$/ui/Popover.svelte";
	import Menu from "$/ui/Menu.svelte";
	import { t } from "$/i18n/index.svelte";
	import { musicWidgetMenuItems } from "./musicWidgetHost.svelte";
	import { createMusicFace } from "./musicFace.svelte";
	import MusicPlayerPopover from "./MusicPlayerPopover.svelte";
	import { useApp } from "./state.svelte";

	/** What plays now, in a few quiet words over the lower corner of a desktop. A press on it opens the player. */
	let { clear = false }: { /** Keeps away from the column of text in the middle of the page. */ clear?: boolean } = $props();
	const app = useApp();
	const face = createMusicFace(app, () => (app.router.page.page === "story" ? app.router.page.id : undefined));
	let widgetMenu = $state<Menu>();
	const shown = $derived(!app.notify?.disguiseMode && (face.current !== null || app.music.manualQueue.length > 0 || !!app.settings?.music.alwaysShown));
</script>

{#snippet words()}
	<Icon name={face.current && !face.playing && !face.waits ? "pause" : "music"} small /><span class="sc-truncate">{[face.title, face.subtitle].filter(Boolean).join(" · ")}</span>
{/snippet}

{#if shown}
	<div class="status" role="presentation" class:waits={face.waits} class:clear data-music-control oncontextmenu={e => widgetMenu?.onContext(e)} onkeydown={e => widgetMenu?.onContextKey(e)}><Popover label={face.label} role="dialog" changes pinned={app.layout.player.pinned} fit end button={words}>{#snippet children(close)}<MusicPlayerPopover {close} />{/snippet}</Popover><Menu bind:this={widgetMenu} unseen label={t("music.widget")} items={musicWidgetMenuItems(app)} /></div>
{/if}

<style>
	/* Lies over the page, so the page keeps its whole height. */
	.status {
		position: absolute;
		z-index: var(--layer-bar);
		right: var(--space-8);
		bottom: calc(var(--space-6) + var(--task-status-height, 0%));
		max-width: min(var(--width-tile), calc(100% - var(--space-16)));
	}
	/* Beside the field for writing, and only the icon where there is no room beside it. */
	.clear {
		max-width: min(var(--width-tile), max(var(--height-control), (100% - var(--width-story)) / 2 - var(--space-16)));
	}
	.status > :global(.wide) {
		max-width: 100%;
		overflow: hidden;
		gap: var(--space-6);
		min-height: var(--height-control-small);
		padding: 0 var(--space-8);
		background-color: var(--color-popover);
		color: var(--color-text-soft);
		font: var(--text-caption);
	}
	.sc-truncate {
		min-width: 0;
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
	}
	/* Something waits for the person. */
	.waits > :global(.wide > .icon) {
		color: var(--color-accent-text, var(--color-accent));
	}
</style>
