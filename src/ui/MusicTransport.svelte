<script lang="ts">
	import type { Snippet } from "svelte";
	import { t } from "$/i18n/index.svelte";
	import IconButton from "./IconButton.svelte";
	let { playing, canPlay, canSkip, onplay, onprevious, onnext, before, middle, after, compact = false }: {
		playing: boolean; canPlay: boolean; canSkip: boolean;
		onplay: () => unknown; onprevious: () => unknown; onnext: () => unknown;
		before?: Snippet; middle?: Snippet; after?: Snippet; compact?: boolean;
	} = $props();
</script>

<div class="controls" class:compact>
	{#if before}{@render before()}{/if}
	<IconButton icon="prevTrack" label={t("music.previous")} disabled={!canSkip} onclick={onprevious} />
	<IconButton icon={playing ? "pause" : "play"} label={t(playing ? "music.pause" : "music.play")} disabled={!canPlay} onclick={onplay} />
	{#if middle}{@render middle()}{/if}
	<IconButton icon="nextTrack" label={t("music.next")} disabled={!canSkip} onclick={onnext} />
	{#if after}{@render after()}{/if}
</div>
<style>
	.controls {
		--size-icon: var(--size-icon-medium);
		--size-icon-glyph: var(--size-icon-glyph-medium);
		display: flex;
		align-items: center;
		justify-content: space-between;
		margin: var(--space-4) calc(-1 * var(--space-6)) 0;
	}
	.compact {
		justify-content: center;
		gap: var(--space-24);
	}
	.controls :global(button:is([aria-pressed="true"], [aria-expanded="true"])) {
		--press-selected: transparent;
		--press-selected-ink: var(--color-text);
	}
	.controls :global(button) { position: relative; }
	.controls :global(button:is([aria-pressed="true"], [aria-expanded="true"])::after) {
		position: absolute;
		bottom: 0;
		left: calc(50% - var(--space-2));
		width: var(--space-4);
		height: var(--space-4);
		border-radius: var(--radius-round);
		background-color: var(--color-accent);
		content: "";
	}
	@media (hover: none) { .controls { flex-wrap: wrap; } }
</style>
