<script lang="ts">
	import type { MusicTrackV1_Serialize as Track, StoryBgmFallbackV1_Serialize as Fallback, StoryRecordV1_Serialize as Story } from "$/lib/bindings";
	import { t } from "$/i18n/index.svelte";
	import AlbumArt from "$/ui/AlbumArt.svelte";
	import Button from "$/ui/Button.svelte";
	import Dialog from "$/ui/Dialog.svelte";
	import IconButton from "$/ui/IconButton.svelte";
	import { showError } from "$/ui/notices.svelte";
	import Picker from "$/ui/Picker.svelte";
	import Select from "$/ui/Select.svelte";
	import Switch from "$/ui/Switch.svelte";
	import TextField from "$/ui/TextField.svelte";
	import { bgmConfigOf, fileNameOf, normalizeBgmLabel, overrideKey, parseYoutubeUrl, validCueLabel, validFileName, validMood, validTitle, withBgmConfig, type StoryBgmConfig, type StoryBgmCue } from "../music";
	import { artOf, creditsOf } from "../music.svelte";
	import { MUSIC } from "../router.svelte";
	import { useApp } from "../state.svelte";
	import Panel from "./Panel.svelte";

	let { story }: { story: Story } = $props();
	const app = useApp();
	const music = app.music;
	const MAX_CUES = 32;
	const config = $derived(bgmConfigOf(story));
	$effect(() => void music.refresh());
	let dbId = $state<string | null>(null);
	$effect(() => {
		const id = story.id;
		void music.databaseId(id).then(found => id === story.id && (dbId = found));
	});

	async function save(change: Partial<StoryBgmConfig>) {
		let patch: Record<string, unknown>;
		try {
			patch = withBgmConfig(story.metaJson, change);
		} catch (error) {
			return showError(t("error.save"), error);
		}
		await app.patchStoryMeta(story.id, patch);
		await music.syncStory(story.id);
	}

	const usable = $derived(music.tracks.filter(track => track.available));
	const trackOptions = $derived([{ value: "", label: t("bgm.noTrack") }, ...music.songs.flatMap(({ track }) => (track.available ? [track] : [])).map(track => ({ value: track.id, label: track.title, detail: creditsOf(track) || undefined }))]);
	/** The file that stands in the list for this one. */
	const listed = (id: string) => music.songs.find(({ copies }) => copies.some(track => track.id === id))?.track.id ?? id;
	/** What other devices can look for when this track is not theirs. */
	function fallbackOf(track: Track | undefined): Fallback | null {
		if (!track || !validTitle(track.title)) return null;
		if (track.source.kind === "youtube") return { kind: "youtube", videoId: track.source.videoId, startSeconds: track.source.startSeconds, title: track.title };
		const name = fileNameOf(track);
		return name && validFileName(name) ? { kind: "local", fileName: name, title: track.title } : null;
	}
	const here = (id: string | null) => !!id && usable.some(track => track.id === id);
	/** Names a file this device does not have. */
	function missingHere(trackId: string | null, fallback: Fallback | null) {
		if (here(trackId) || fallback?.kind === "youtube") return false;
		if (fallback?.kind === "local") return !usable.some(track => fileNameOf(track)?.toLowerCase() === fallback.fileName.toLowerCase());
		return trackId !== null;
	}

	let chosen = $state<"none" | "track" | "playlist" | null>(null);
	const defaultKind = $derived(chosen ?? (config.defaultPlaylistId ? "playlist" : config.defaultTrackId || config.defaultFallback ? "track" : "none"));
	function pickKind(kind: "none" | "track" | "playlist") {
		chosen = kind;
		if (kind === "none") void save({ defaultTrackId: null, defaultPlaylistId: null, defaultFallback: null });
		if (kind === "playlist" && music.playlists[0]) void save({ defaultPlaylistId: music.playlists[0].id, defaultTrackId: null, defaultFallback: null });
	}
	const pickDefault = (id: string) => save({ defaultTrackId: id || null, defaultPlaylistId: null, defaultFallback: fallbackOf(usable.find(track => track.id === id)) });
	const defaultMissing = $derived(defaultKind === "track" && missingHere(config.defaultTrackId, config.defaultFallback));
	const defaultOwn = $derived(dbId ? (music.library.localDefaultOverrides[overrideKey(dbId, story.id)] ?? "") : "");
	async function relinkDefault(trackId: string) {
		if (!dbId) return;
		await music.setDefaultOverride(dbId, story.id, trackId || null);
		await music.syncStory(story.id);
	}
	const cueOwn = (label: string) => (dbId ? (music.library.localCueOverrides[overrideKey(dbId, story.id, normalizeBgmLabel(label))] ?? "") : "");
	async function relinkCue(label: string, trackId: string) {
		if (!dbId) return;
		await music.setCueOverride(dbId, story.id, label, trackId || null);
		await music.syncStory(story.id);
	}

	const playing = $derived(normalizeBgmLabel(music.activeStoryCue ?? ""));
	const titleOf = (cue: StoryBgmCue) => usable.find(track => track.id === cue.trackId)?.title ?? cue.fallback?.title ?? null;

	/** The cue being written, and where it stands. A new one has no place yet. */
	let editing = $state<{ at: number | null; label: string; mood: string; trackId: string; url: string } | null>(null);
	let wrong = $state<string | null>(null);
	const edit = (at: number | null) => {
		const cue = at === null ? null : config.cues[at];
		wrong = null;
		editing = { at, label: cue?.label ?? "", mood: cue?.mood ?? "", trackId: cue?.trackId ?? "", url: "" };
	};
	async function saveCue() {
		if (!editing) return;
		const { at, mood } = editing;
		const label = editing.label.trim();
		const normalized = normalizeBgmLabel(label);
		if (!validCueLabel(label)) return void (wrong = t("bgm.labelWrong"));
		if (config.cues.some((cue, i) => i !== at && normalizeBgmLabel(cue.label) === normalized)) return void (wrong = t("bgm.labelTaken"));
		if (!validMood(mood)) return void (wrong = t("bgm.moodWrong"));
		let trackId = editing.trackId || null;
		let fallback = fallbackOf(usable.find(track => track.id === trackId));
		if (editing.url.trim()) {
			const parsed = parseYoutubeUrl(editing.url.trim());
			if (!parsed) return void (wrong = t("music.ytInvalid"));
			const added = await music.addYoutube(parsed.url, label);
			if (!added) return;
			trackId = added.id;
			fallback = fallbackOf(added);
		} else if (at !== null && trackId === config.cues[at].trackId) fallback = fallback ?? config.cues[at].fallback;
		const cue: StoryBgmCue = { label, mood, trackId, fallback };
		const cues = at === null ? [...config.cues, cue] : config.cues.map((old, i) => (i === at ? cue : old));
		editing = null;
		await save({ cues });
	}
	const removeCue = (at: number) => save({ cues: config.cues.filter((_, i) => i !== at) });
</script>

{#snippet art(id: string)}{@const track = usable.find(x => x.id === id)}{#if track}<AlbumArt of={artOf(track)} />{/if}{/snippet}

<Panel>
	<section aria-label={t("side.bgm")}>
		<h2>{t("side.bgm")}</h2>
		<div class="line"><span aria-hidden="true">{t("bgm.enabled")}</span><Switch label={t("bgm.enabled")} checked={config.enabled} onchange={enabled => save({ enabled })} /></div>
		<div class="line"><span aria-hidden="true">{t("bgm.autoSwitch")}</span><Switch label={t("bgm.autoSwitch")} checked={config.autoSwitch} disabled={!config.enabled} onchange={autoSwitch => save({ autoSwitch })} /></div>
		<p class="note">{t(app.settings?.music.autoplayInStory === false ? "bgm.autoplayOff" : "bgm.help")}</p>
		{#if !usable.length}<p class="note">{t("bgm.noMusic")}</p><div><Button onclick={() => app.router.go({ page: "settings", tab: "chat", item: MUSIC })}>{t("music.setFolder")}</Button></div>{/if}
	</section>
	<hr />
	<section aria-label={t("bgm.default")}>
		<h2>{t("bgm.default")}</h2>
		<div class="row">
			<span aria-hidden="true">{t("bgm.defaultKind")}</span>
			<Select
				label={t("bgm.defaultKind")}
				value={defaultKind}
				options={[
					{ value: "none", label: t("bgm.kind.none") },
					{ value: "track", label: t("bgm.kind.track") },
					{ value: "playlist", label: t("bgm.kind.playlist") },
				]}
				onchange={pickKind}
			/>
		</div>
		{#if defaultKind === "track"}
			<div class="row">
				<span aria-hidden="true">{t("bgm.track")}</span>
				<div class="control">
					<Picker lead={art} label={t("bgm.track")} value={here(config.defaultTrackId) ? listed(config.defaultTrackId!) : ""} options={trackOptions} onchange={pickDefault} />
					<IconButton icon="play" label={t("bgm.preview")} disabled={!here(config.defaultTrackId)} onclick={() => config.defaultTrackId && music.playTrack(config.defaultTrackId)} />
				</div>
			</div>
		{:else if defaultKind === "playlist"}
			{#if music.playlists.length}
				<div class="row">
					<span aria-hidden="true">{t("bgm.playlist")}</span>
					<div class="control">
						<Select label={t("bgm.playlist")} value={config.defaultPlaylistId ?? ""} options={[{ value: "", label: t("bgm.noTrack") }, ...music.playlists.map(list => ({ value: list.id, label: list.name }))]} onchange={id => save({ defaultPlaylistId: id || null, defaultTrackId: null, defaultFallback: null })} />
						<IconButton icon="play" label={t("bgm.preview")} disabled={!config.defaultPlaylistId} onclick={() => config.defaultPlaylistId && music.playPlaylist(config.defaultPlaylistId)} />
					</div>
				</div>
			{:else}<p class="note">{t("bgm.noPlaylists")}</p>{/if}
		{/if}
		{#if defaultMissing}
			<p class="note">{t("bgm.notHere", { title: config.defaultFallback?.title ?? t("bgm.kind.track") })}</p>
			<div class="row"><span aria-hidden="true">{t("bgm.relink")}</span><Picker lead={art} label={t("bgm.relink")} value={listed(defaultOwn)} options={trackOptions} onchange={relinkDefault} /></div>
		{/if}
	</section>
	<hr />
	<section aria-label={t("bgm.cues")}>
		<h2>{t("bgm.cues")} <small>{config.cues.length}/{MAX_CUES}</small></h2>
		{#each config.cues as cue, i (cue.label)}
			{@const active = playing !== null && normalizeBgmLabel(cue.label) === playing}
			{@const title = titleOf(cue)}
			<div class="cue" class:active>
				<div class="line">
					<b>{cue.label}</b>
					{#if active}<span class="badge">{t("bgm.playing")}</span>{/if}
					<IconButton icon="edit" label={t("bgm.editCue", { label: cue.label })} onclick={() => edit(i)} />
					<IconButton icon="trash" label={t("bgm.removeCue", { label: cue.label })} onclick={() => removeCue(i)} />
				</div>
				{#if cue.mood}<p class="note">{cue.mood}</p>{/if}
				<p class="note">{title ?? t("bgm.noTrack")}</p>
				{#if missingHere(cue.trackId, cue.fallback)}
					<div class="row"><span aria-hidden="true">{t("bgm.relink")}</span><Picker lead={art} label={t("bgm.relinkOf", { label: cue.label })} value={listed(cueOwn(cue.label))} options={trackOptions} onchange={id => relinkCue(cue.label, id)} /></div>
				{/if}
			</div>
		{:else}
			<p class="note">{t("bgm.noCues")}</p>
		{/each}
		<div><Button disabled={config.cues.length >= MAX_CUES} onclick={() => edit(null)}>{t("bgm.addCue")}</Button></div>
	</section>
</Panel>

{#if editing}
	<Dialog title={t(editing.at === null ? "bgm.addCue" : "bgm.editCueTitle")} onclose={() => (editing = null)}>
		<form class="form" onsubmit={e => (e.preventDefault(), void saveCue())}>
			<TextField label={t("bgm.label")} bind:value={editing.label} maxlength={48} placeholder={t("bgm.labelHint")} />
			<TextField label={t("bgm.mood")} bind:value={editing.mood} maxlength={160} placeholder={t("bgm.moodHint")} />
			<div class="pick"><span aria-hidden="true">{t("bgm.track")}</span><Picker lead={art} label={t("bgm.track")} value={listed(editing.trackId)} options={trackOptions} onchange={id => editing && (editing.trackId = id)} /></div>
			<TextField label={t("bgm.orYoutube")} bind:value={editing.url} placeholder="https://youtu.be/..." />
			{#if wrong}<p class="wrong" role="alert">{wrong}</p>{/if}
			<div class="end"><Button onclick={() => (editing = null)}>{t("common.cancel")}</Button><Button look="primary" type="submit" disabled={!editing.label.trim()}>{t("common.save")}</Button></div>
		</form>
	</Dialog>
{/if}

<style>
	.line {
		display: flex;
		align-items: center;
		justify-content: space-between;
		gap: var(--space-8);
		min-height: var(--height-control);
		font: var(--text-body);
	}
	.cue {
		display: flex;
		flex-direction: column;
		gap: var(--space-2);
		padding-bottom: var(--space-4);
	}
	.cue b {
		flex: 1;
		min-width: 0;
		overflow: hidden;
		font: var(--text-body-medium);
		text-overflow: ellipsis;
		white-space: nowrap;
	}
	.active b {
		color: var(--color-accent-text);
	}
	.badge {
		padding: 0 var(--space-6);
		border-radius: var(--radius-badge);
		background-color: var(--color-accent-soft);
		color: var(--color-text);
		font: var(--text-caption-medium);
		white-space: nowrap;
	}
	.form {
		display: flex;
		flex-direction: column;
		gap: var(--space-12);
	}
	.pick {
		display: flex;
		flex-direction: column;
		gap: var(--space-4);
		color: var(--color-text-soft);
	}
	.wrong {
		color: var(--color-danger-text);
		font: var(--text-caption);
	}
	.end {
		display: flex;
		justify-content: flex-end;
		gap: var(--space-8);
	}
</style>
