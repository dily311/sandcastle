<script lang="ts">
	import { t } from "$/i18n/index.svelte";
	import IconButton from "$/ui/IconButton.svelte";
	import Popover from "$/ui/Popover.svelte";
	import MusicPlayerPopover from "./MusicPlayerPopover.svelte";
	import { useApp } from "./state.svelte";

	let { storyId }: { storyId?: string } = $props();
	const app = useApp();
	const music = app.music;
	const current = $derived(music.current);
	/** The person has to do something before it plays. */
	const asks = $derived(music.statusKind === "blocked_autoplay" || music.statusKind === "yt_consent_required" || music.statusKind === "browser_external_only");
	const failed = $derived(music.statusKind === "file_missing" || music.statusKind === "unsupported_codec" || music.statusKind === "io_error" || music.statusKind === "yt_error");
	const label = $derived(asks ? t("music.playerAsks") : failed ? t("music.playerFailed") : current ? t("music.playerOf", { title: current.title }) : t("music.player"));
	const title = $derived(current?.title ?? t("music.player"));
	const subtitle = $derived.by(() => {
		if (!current) return storyId && music.activeStoryCue ? music.activeStoryCue : "";
		if (current.artist) return current.artist;
		if (asks) return t(music.statusKind === "yt_consent_required" ? "music.allowYoutube" : music.statusKind === "browser_external_only" ? "music.openExternal" : "music.play");
		if (failed) return t(music.statusKind === "file_missing" ? "music.unavailable" : "music.retry");
		if (current.source.kind === "youtube") return t("music.source.youtube");
		return "";
	});
	const playing = $derived(music.playing);
</script>

{#snippet face()}
	<span class="meta">
		<span class="title">{title}</span>
		{#if subtitle}<span class="artist">{subtitle}</span>{/if}
	</span>
{/snippet}

<div class="wrap">
	<div class="bar" class:asks={asks || failed} data-music-control>
		<Popover {label} role="dialog" changes fit button={face}>{#snippet children(close)}<MusicPlayerPopover {close} />{/snippet}</Popover>
		{#if asks}
			<IconButton icon="play" label={t("music.play")} onclick={() => music.resume()} />
		{:else}
			<IconButton icon={playing ? "pause" : "play"} label={t(playing ? "music.pause" : "music.play")} disabled={!current} onclick={() => (playing ? music.pause() : music.resume())} />
		{/if}
	</div>
</div>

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
		padding: var(--space-4) var(--space-4) var(--space-4) var(--space-12);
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
	.meta {
		display: flex;
		flex: 1;
		align-items: baseline;
		gap: var(--space-8);
		min-width: 0;
		overflow: hidden;
	}
	.title {
		flex: 0 1 auto;
		min-width: 0;
		overflow: hidden;
		color: var(--color-text);
		font: var(--text-body-medium);
		text-overflow: ellipsis;
		white-space: nowrap;
	}
	.artist {
		flex: 0 2 auto;
		min-width: 0;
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
