<script lang="ts">
	import { t, type TextKey } from "$/i18n/index.svelte";
	import { openMusicTab } from "$/pages/library/musicTab.svelte";
	import AlbumArt from "$/ui/AlbumArt.svelte";
	import Button from "$/ui/Button.svelte";
	import Icon from "$/ui/Icon.svelte";
	import IconButton from "$/ui/IconButton.svelte";
	import Range from "$/ui/Range.svelte";
	import { DEFAULT_MUSIC, formatDuration } from "./music";
	import { useApp } from "./state.svelte";

	let { close }: { close: () => void } = $props();
	const app = useApp();
	const music = app.music;
	const settings = $derived(app.settings?.music ?? DEFAULT_MUSIC);
	const current = $derived(music.current);
	const youtube = $derived(current?.source.kind === "youtube" ? current.source : null);
	const browser = app.transport.remoteInfo?.mode === "browser";
	const source = $derived<TextKey>(music.origin === "story" ? "music.source.story" : youtube ? "music.source.youtube" : "music.source.local");
	const playing = $derived(music.playing || music.buffering);
	const ytErrors: Record<number, TextKey> = { 2: "music.ytError.2", 5: "music.ytError.5", 100: "music.ytError.100", 101: "music.ytError.101", 150: "music.ytError.101", 153: "music.ytError.153" };
	const ytError = $derived(music.ytErrorCode !== null && ytErrors[music.ytErrorCode] ? t(ytErrors[music.ytErrorCode]) : t("music.ytError.other"));
	const repeatNext = { off: "all", all: "one", one: "off" } as const;
	const repeatLabel = { off: "music.repeatOff", all: "music.repeatAll", one: "music.repeatOne" } as const;

	let seeking = $state<number | null>(null);
	const setMusic = (patch: Partial<typeof settings>) => app.change({ music: { ...settings, ...patch } });

	async function allowYoutube() {
		await setMusic({ allowYoutubeEmbed: true });
		if (app.settings?.music.allowYoutubeEmbed) await music.retry();
	}
	function manage() {
		openMusicTab();
		close();
		app.router.go({ page: "library" });
	}
</script>

<div class="player" data-music-control>
	<header>
		<AlbumArt of={current?.source ?? null} large />
		<div class="title">
			<b>{current?.title ?? t("music.nothing")}</b>
			{#if current?.artist}<span>{current.artist}</span>{/if}
			{#if current?.album}<span>{current.album}</span>{/if}
			{#if current}<span><span class="badge">{t(source)}</span></span>{/if}
		</div>
	</header>

	{#if music.statusKind === "blocked_autoplay"}
		<div class="notice" role="status"><p>{t("music.blocked")}</p><Button onclick={() => music.resume()}><Icon name="play" small />{t("music.play")}</Button></div>
	{:else if music.statusKind === "yt_consent_required"}
		<div class="notice" role="status">
			<p>{t("music.consentNeeded")}</p>
			<div class="actions">
				<Button onclick={allowYoutube}>{t("music.allowYoutube")}</Button>
				{#if youtube}<Button onclick={() => music.openYoutubeExternal(youtube.videoId, youtube.startSeconds)}>{t("music.openExternal")}</Button>{/if}
			</div>
		</div>
	{:else if music.statusKind === "browser_external_only"}
		<div class="notice" role="status">
			<p>{t("music.browserOnly")}</p>
			{#if music.externalUrl}<a class="link" href={music.externalUrl} target="_blank" rel="noopener noreferrer"><Icon name="youtube" small />{t("music.openExternal")}</a>{/if}
		</div>
	{:else if music.statusKind === "file_missing"}
		<div class="notice danger" role="alert"><p>{t("music.fileMissing")}{#if music.errorMessage}<br /><small>{music.errorMessage}</small>{/if}</p></div>
	{:else if music.statusKind === "unsupported_codec"}
		<div class="notice danger" role="alert"><p>{t("music.unsupported")}{#if music.errorMessage}<br /><small>{music.errorMessage}</small>{/if}</p></div>
	{:else if music.statusKind === "io_error"}
		<div class="notice danger" role="alert"><p>{t("music.ioError")}</p><Button onclick={() => music.retry()}><Icon name="refresh" small />{t("music.retry")}</Button></div>
	{:else if music.statusKind === "yt_error"}
		<div class="notice danger" role="alert">
			<p>{ytError}</p>
			{#if youtube && !browser}<Button onclick={() => music.openYoutubeExternal(youtube.videoId, youtube.startSeconds)}>{t("music.openExternal")}</Button>{/if}
		</div>
	{/if}

	<div class="seek">
		<Range
			label={t("music.seek")}
			value={music.currentTime}
			max={Math.max(1, music.duration)}
			disabled={!current || !music.duration}
			oninput={at => (seeking = at)}
			onchange={at => {
				music.seek(at);
				seeking = null;
			}}
		/>
		<div class="times"><span>{formatDuration(seeking ?? music.currentTime)}</span><span>{formatDuration(music.duration)}</span></div>
	</div>

	<div class="controls">
		<IconButton icon="shuffle" label={t("music.shuffle")} aria-pressed={music.shuffle} onclick={() => (music.shuffle = !music.shuffle)} />
		<IconButton icon="prevTrack" label={t("music.previous")} disabled={music.queue.length < 2} onclick={() => music.previous()} />
		<IconButton icon={playing ? "pause" : "play"} label={t(playing ? "music.pause" : "music.play")} disabled={!current} onclick={music.toggle} />
		<IconButton icon="nextTrack" label={t("music.next")} disabled={music.queue.length < 2} onclick={() => music.next()} />
		<IconButton icon={music.repeat === "one" ? "repeatOne" : "repeat"} label={t(repeatLabel[music.repeat])} aria-pressed={music.repeat !== "off"} onclick={() => (music.repeat = repeatNext[music.repeat])} />
	</div>

	<div class="volume">
		<IconButton icon={settings.muted ? "mute" : "speaker"} label={t(settings.muted ? "music.unmute" : "music.mute")} aria-pressed={settings.muted} onclick={() => setMusic({ muted: !settings.muted })} />
		<Range label={t("music.volume")} value={settings.volume} max={100} onchange={volume => setMusic({ volume })} />
	</div>

	{#if music.queue.length > 1}
		<section aria-label={t("music.queue")}>
			<h3>{t("music.queue")}</h3>
			<ol>
				{#each music.queue as item, i (item.key)}
					<li><button type="button" class="sc-press sc-press-inset" aria-current={i === music.queueIndex ? "true" : undefined} onclick={() => music.playItem(item, music.queue)}><span>{item.title}</span>{#if i === music.queueIndex}<Icon name="music" small />{/if}</button></li>
				{/each}
			</ol>
		</section>
	{/if}
	<Button onclick={manage}><Icon name="library" small />{t("music.manage")}</Button>
</div>

<style>
	.player {
		display: flex;
		flex-direction: column;
		gap: var(--space-12);
		width: min(var(--width-popover), 100%);
		padding: var(--space-8);
	}
	header {
		display: flex;
		align-items: center;
		gap: var(--space-10);
		min-width: 0;
	}
	.title {
		display: flex;
		flex: 1;
		flex-direction: column;
		min-width: 0;
	}
	.title b,
	.title > span {
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
	}
	.title b {
		font: var(--text-body-strong);
	}
	.title > span {
		display: flex;
		align-items: center;
		gap: var(--space-6);
		color: var(--color-text-soft);
		font: var(--text-caption);
	}
	.badge {
		padding: 0 var(--space-6);
		border-radius: var(--radius-badge);
		background-color: var(--color-accent-soft);
		color: var(--color-text);
		font: var(--text-caption-medium);
	}
	.notice {
		display: flex;
		flex-direction: column;
		align-items: flex-start;
		gap: var(--space-8);
		padding: var(--space-10) var(--space-12);
		border-radius: var(--radius-control);
		background-color: var(--color-accent-soft);
		font: var(--text-body);
	}
	.notice.danger {
		background-color: var(--color-danger-soft);
	}
	.notice small {
		color: var(--color-text-soft);
		font: var(--text-caption);
		overflow-wrap: anywhere;
	}
	.actions {
		display: flex;
		flex-wrap: wrap;
		gap: var(--space-8);
	}
	.link {
		display: inline-flex;
		align-items: center;
		gap: var(--space-6);
		color: var(--color-accent-text);
		font: var(--text-body-medium);
	}
	.seek {
		display: flex;
		flex-direction: column;
		gap: var(--space-2);
	}
	.times {
		display: flex;
		justify-content: space-between;
		color: var(--color-text-soft);
		font: var(--text-caption);
		font-variant-numeric: tabular-nums;
	}
	.controls {
		display: flex;
		align-items: center;
		justify-content: space-between;
	}
	.volume {
		display: flex;
		align-items: center;
		gap: var(--space-8);
	}
	h3 {
		color: var(--color-text-soft);
		font: var(--text-caption-medium);
	}
	ol {
		display: flex;
		flex-direction: column;
		max-height: var(--height-banner);
		margin: var(--space-4) 0 0;
		padding: 0;
		overflow-y: auto;
		list-style: none;
	}
	ol button {
		display: flex;
		align-items: center;
		gap: var(--space-8);
		width: 100%;
		min-height: var(--height-control);
		padding: 0 var(--space-8);
		border-radius: var(--radius-control);
		text-align: left;
	}
	ol button span {
		flex: 1;
		min-width: 0;
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
	}
</style>
