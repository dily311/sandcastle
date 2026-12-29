<script lang="ts">
	import { t } from "$/i18n/index.svelte";
	import IconButton from "$/ui/IconButton.svelte";
	import Popover from "$/ui/Popover.svelte";
	import MusicPlayerPopover from "./MusicPlayerPopover.svelte";
	import { useApp } from "./state.svelte";

	const app = useApp();
	const music = app.music;
	const current = $derived(music.current);
	/** The person has to do something before it plays. */
	const asks = $derived(music.statusKind === "blocked_autoplay" || music.statusKind === "yt_consent_required" || music.statusKind === "browser_external_only");
	const failed = $derived(music.statusKind === "file_missing" || music.statusKind === "unsupported_codec" || music.statusKind === "io_error" || music.statusKind === "yt_error");
	const compact = $derived(app.layout.narrow || !current);
	const label = $derived(asks ? t("music.playerAsks") : failed ? t("music.playerFailed") : current ? t("music.playerOf", { title: current.title }) : t("music.player"));
	const playing = $derived(music.playing);
</script>

{#snippet face()}<span class="name">{current?.title}</span>{/snippet}

<span class="mini" class:compact class:asks={asks || failed} data-music-control>
	{#if compact}
		<Popover {label} icon="music" role="dialog" changes>{#snippet children(close)}<MusicPlayerPopover {close} />{/snippet}</Popover>
	{:else}
		<Popover {label} icon="music" role="dialog" changes button={face}>{#snippet children(close)}<MusicPlayerPopover {close} />{/snippet}</Popover>
		{#if asks}
			<IconButton icon="play" label={t("music.play")} onclick={() => music.resume()} />
		{:else}
			<IconButton icon={playing ? "pause" : "play"} label={t(playing ? "music.pause" : "music.play")} onclick={() => (playing ? music.pause() : music.resume())} />
		{/if}
	{/if}
</span>

<style>
	.mini {
		position: relative;
		display: flex;
		flex-shrink: 1;
		align-items: center;
		min-width: 0;
		max-width: var(--width-side);
		pointer-events: auto;
	}
	.compact {
		flex-shrink: 0;
	}
	.mini:not(.compact) {
		--height-pick: var(--height-control);
	}
	.mini:not(.compact) > :global(.wide) {
		flex-direction: row-reverse;
		padding: 0 var(--space-8);
	}
	.name {
		flex: 1;
		min-width: 0;
		overflow: hidden;
		font: var(--text-body);
		text-overflow: ellipsis;
		white-space: nowrap;
	}
	/* Something waits for the person: a small mark at the corner of the button. */
	.asks::after {
		content: "";
		position: absolute;
		top: var(--space-4);
		left: var(--space-4);
		width: var(--size-point-used);
		height: var(--size-point-used);
		border-radius: var(--radius-round);
		background-color: var(--color-accent);
		pointer-events: none;
	}
</style>
