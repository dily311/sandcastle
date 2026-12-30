<script lang="ts">
	import Icon from "$/ui/Icon.svelte";
	import Popover from "$/ui/Popover.svelte";
	import { createMusicFace } from "./musicFace.svelte";
	import MusicPlayerPopover from "./MusicPlayerPopover.svelte";
	import { useApp } from "./state.svelte";

	/** What plays now, in one quiet line at the lower corner of a desktop. A press on it opens the player. */
	const app = useApp();
	const face = createMusicFace(app, () => (app.router.page.page === "story" ? app.router.page.id : undefined));
</script>

{#snippet words()}
	<Icon name={face.playing || face.waits ? "music" : "pause"} small /><span class="sc-truncate">{[face.title, face.subtitle].filter(Boolean).join(" · ")}</span>
{/snippet}

{#if face.shown && face.current}
	<div class="status" class:waits={face.waits} data-music-control><Popover label={face.label} role="dialog" changes fit button={words}>{#snippet children(close)}<MusicPlayerPopover {close} />{/snippet}</Popover></div>
{/if}

<style>
	.status {
		position: relative;
		z-index: var(--layer-content);
		display: flex;
		flex: none;
		justify-content: flex-end;
		padding: 0 var(--space-8) var(--space-4);
	}
	.status > :global(.wide) {
		gap: var(--space-6);
		width: auto;
		max-width: min(100%, var(--width-dialog));
		min-height: var(--height-control-small);
		padding: 0 var(--space-8);
		background-color: transparent;
		color: var(--color-text-soft);
		font: var(--text-caption);
	}
	/* Something waits for the person. */
	.waits > :global(.wide > .icon) {
		color: var(--color-accent-text, var(--color-accent));
	}
</style>
