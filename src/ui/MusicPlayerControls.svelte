<script lang="ts">
	import { t } from "$/i18n/index.svelte";
	import type { Repeat } from "$/app/music.svelte";
	import MusicTransport from "./MusicTransport.svelte";
	import IconButton from "./IconButton.svelte";
	import Range from "./Range.svelte";
	const repeatNext = { off: "all", all: "one", one: "off" } as const;
	const repeatLabel = { off: "music.repeatOff", all: "music.repeatAll", one: "music.repeatOne" } as const;
	let { playing, canPlay, canSkip, listed, shuffle, repeat, muted, volume, disabled = false, sheet = false, onplay, onprevious, onnext, onlist, onshuffle, onrepeat, onmute, onvolume }: {
		playing: boolean; canPlay: boolean; canSkip: boolean; listed: boolean; shuffle: boolean; repeat: Repeat; muted: boolean; volume: number;
		disabled?: boolean; sheet?: boolean; onplay: () => unknown; onprevious: () => unknown; onnext: () => unknown;
		onlist: (listed: boolean) => unknown; onshuffle: (enabled: boolean) => unknown; onrepeat: (repeat: Repeat) => unknown; onmute: (muted: boolean) => unknown; onvolume: (volume: number) => unknown;
	} = $props();
</script>

<MusicTransport {playing} canPlay={!disabled && canPlay} canSkip={!disabled && canSkip} {onplay} {onprevious} {onnext}>
	{#snippet before()}
		<IconButton icon="playlist" label={t("music.queue")} aria-expanded={listed} aria-haspopup={sheet ? "dialog" : undefined} {disabled} onclick={() => onlist(!listed)} />
		<IconButton icon="shuffle" label={t("music.shuffle")} aria-pressed={shuffle} {disabled} onclick={() => onshuffle(!shuffle)} />
	{/snippet}
	{#snippet after()}
		<IconButton icon={repeat === "one" ? "repeatOne" : "repeat"} label={t(repeatLabel[repeat])} aria-pressed={repeat !== "off"} {disabled} onclick={() => onrepeat(repeatNext[repeat])} />
		<div class="volume">
			<IconButton icon={muted ? "mute" : "speaker"} label={t(muted ? "music.unmute" : "music.mute")} aria-pressed={muted} {disabled} onclick={() => onmute(!muted)} />
			<div class="slide"><Range label={t("music.volume")} value={volume} max={100} {disabled} onchange={onvolume} /></div>
		</div>
	{/snippet}
</MusicTransport>
<style>
	.volume {
		position: relative;
		display: flex;
	}
	.slide {
		--edge-shadow: var(--shadow-popover);
		position: absolute;
		right: 0;
		bottom: 100%;
		display: flex;
		width: var(--width-tile);
		padding: var(--space-8) var(--space-12);
		border-radius: var(--radius-control);
		background-color: var(--color-popover);
		box-shadow: var(--shadow-popover);
		opacity: 0;
		visibility: hidden;
		transition: opacity var(--motion-hover) var(--ease-in-out);
	}
	.volume:is(:hover, :focus-within) .slide {
		opacity: 1;
		visibility: visible;
	}
	@media (hover: none) {
		.volume {
			flex: 1 0 100%;
			align-items: center;
			gap: var(--space-8);
		}
		.slide {
			position: static;
			flex: 1;
			padding: 0;
			box-shadow: none;
			opacity: 1;
			visibility: visible;
		}
	}
</style>
