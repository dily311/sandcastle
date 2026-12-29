<script lang="ts">
	import type { MusicPlaylistV1 as Playlist, MusicTrackV1_Serialize as Track } from "$/lib/bindings";
	import { DEFAULT_MUSIC, formatDuration, parseYoutubeUrl } from "$/app/music";
	import { useApp } from "$/app/state.svelte";
	import { t } from "$/i18n/index.svelte";
	import Button from "$/ui/Button.svelte";
	import Dialog from "$/ui/Dialog.svelte";
	import EmptyState from "$/ui/EmptyState.svelte";
	import Icon from "$/ui/Icon.svelte";
	import IconButton from "$/ui/IconButton.svelte";
	import ListTools from "$/ui/ListTools.svelte";
	import Menu, { type MenuItem } from "$/ui/Menu.svelte";
	import NameDialog from "$/ui/NameDialog.svelte";
	import RadioGroup from "$/ui/RadioGroup.svelte";
	import Select from "$/ui/Select.svelte";
	import TextField from "$/ui/TextField.svelte";

	const app = useApp();
	const music = app.music;
	const disguised = $derived(!!app.notify?.disguiseMode);
	const android = typeof navigator !== "undefined" && /Android/.test(navigator.userAgent);
	const browser = app.transport.remoteInfo?.mode === "browser";
	$effect(() => void music.refresh());

	const views = ["tracks", "folders", "youtube", "playlists"] as const;
	let view = $state<(typeof views)[number]>("tracks");

	let query = $state("");
	let source = $state<"all" | "local" | "youtube">("all");
	const isYoutube = (track: Track) => track.source.kind === "youtube";
	const shown = $derived.by(() => {
		const words = query.trim().toLocaleLowerCase();
		return music.tracks.filter(track => {
			if (source !== "all" && isYoutube(track) !== (source === "youtube")) return false;
			return !words || [track.title, track.artist, ...track.tags].some(x => x.toLocaleLowerCase().includes(words));
		});
	});
	const missing = $derived(music.tracks.filter(track => !track.available).length);
	const playable = $derived(shown.filter(track => track.available).map(track => track.id));

	let editing = $state.raw<Track | null>(null);
	let fields = $state({ title: "", artist: "", tags: "" });
	function edit(track: Track) {
		editing = track;
		fields = { title: track.title, artist: track.artist, tags: track.tags.join(", ") };
	}
	async function saveEdit() {
		const track = editing;
		if (!track || !fields.title.trim()) return;
		const tags = [...new Set(fields.tags.split(",").map(tag => tag.trim()).filter(Boolean))];
		if (await music.updateTrack(track.id, fields.title.trim(), fields.artist.trim(), tags)) editing = null;
	}

	/** What a new playlist starts with, while its name is asked. */
	let naming = $state.raw<{ playlist: Playlist | null; trackIds: string[] } | null>(null);
	async function named(name: string) {
		const asked = naming;
		naming = null;
		if (asked) await music.upsertPlaylist(asked.playlist?.id ?? null, name, asked.playlist?.trackIds ?? asked.trackIds);
	}
	const addTo = (playlist: Playlist, trackId: string) => (playlist.trackIds.includes(trackId) ? null : music.upsertPlaylist(playlist.id, playlist.name, [...playlist.trackIds, trackId]));
	function trackMenu(track: Track): MenuItem[] {
		return [
			{ label: t("music.edit"), icon: "edit", run: () => edit(track) },
			{
				label: t("music.addToPlaylist"),
				icon: "plus",
				items: [...music.playlists.map(playlist => ({ label: playlist.name, checked: playlist.trackIds.includes(track.id), run: () => void addTo(playlist, track.id) })), { label: t("music.newPlaylist"), icon: "plus" as const, separated: music.playlists.length > 0, run: () => (naming = { playlist: null, trackIds: [track.id] }) }],
			},
			{ label: t("music.remove"), icon: "trash", danger: true, separated: true, run: () => void music.removeTrack(track.id) },
		];
	}

	let path = $state("");
	const typedPath = $derived(path.trim().replace(/^"(.*)"$/, "$1").trim());
	async function addPath(kind: "folder" | "file") {
		const done = kind === "folder" ? await music.addFolder(typedPath) : await music.addLocalFile(typedPath);
		if (done) path = "";
	}
	const countOf = (folderId: string) => music.tracks.filter(track => (track.source.kind === "local_folder_file" || track.source.kind === "android_saf_folder_file") && track.source.folderId === folderId).length;

	let url = $state("");
	let ytTitle = $state("");
	const parsed = $derived(parseYoutubeUrl(url.trim()));
	const settings = $derived(app.settings?.music ?? DEFAULT_MUSIC);
	async function addYoutube(e: SubmitEvent) {
		e.preventDefault();
		if (!parsed) return;
		if (await music.addYoutube(url.trim(), ytTitle.trim() || null)) [url, ytTitle] = ["", ""];
	}

	let openList = $state<string | null>(null);
	const list = $derived(music.playlists.find(playlist => playlist.id === openList));
	const trackOf = (id: string) => music.tracks.find(track => track.id === id);
	function move(playlist: Playlist, at: number, by: number) {
		const ids = [...playlist.trackIds];
		[ids[at], ids[at + by]] = [ids[at + by], ids[at]];
		return music.upsertPlaylist(playlist.id, playlist.name, ids);
	}
	const without = (playlist: Playlist, at: number) => music.upsertPlaylist(playlist.id, playlist.name, playlist.trackIds.filter((_, i) => i !== at));
</script>

<div class="music">
	<RadioGroup label={t("music.views")} value={view} options={views.map(value => ({ value, label: t(`music.view.${value}`) }))} onchange={next => ((view = next), (openList = null))} />

	{#if view === "tracks"}
		<ListTools search={t("music.searchTracks")} bind:query changed={source !== "all"} onreset={() => (source = "all")} settings={[{ id: "source", icon: "filter", label: t("music.source"), choices: (["all", "local", "youtube"] as const).map(value => ({ label: t(`music.source.${value}`), checked: source === value, pick: () => (source = value) })) }]} />
		{#if missing}
			<div class="notice" role="status"><p>{t("music.missingCount", { count: String(missing) })}</p><Button onclick={() => music.pruneMissing()}><Icon name="trash" small />{t("music.prune")}</Button></div>
		{/if}
		{#if shown.length}
			<ul class="sc-rows" aria-label={t("music.view.tracks")}>
				{#each shown as track (track.id)}
					<li class="line">
						<IconButton icon="play" label={t("music.playOf", { title: track.title })} disabled={disguised || !track.available} onclick={() => music.playTrack(track.id, playable)} />
						<div class="text">
							<b>{track.title}</b>
							{#if track.artist || track.tags.length}<small>{[track.artist, ...track.tags.map(tag => `#${tag}`)].filter(Boolean).join(" · ")}</small>{/if}
						</div>
						{#if isYoutube(track)}<span class="badge"><Icon name="youtube" small />YouTube</span>{/if}
						{#if !track.available}<span class="badge warn">{t("music.unavailable")}</span>{/if}
						<Menu label={t("music.trackMenu", { title: track.title })} items={trackMenu(track)} />
					</li>
				{/each}
			</ul>
		{:else if music.tracks.length}
			<EmptyState icon="search" title={t("common.noMatch")} />
		{:else}
			<EmptyState icon="music" title={t("music.emptyTracks")} body={t("music.emptyTracksBody")} />
		{/if}
	{:else if view === "folders"}
		<div class="actions">
			<Button onclick={() => music.pickFolder(true)}><Icon name="folder" small />{t("music.pickFolder")}</Button>
			<Button onclick={() => music.pickFiles()}><Icon name="music" small />{t("music.pickFiles")}</Button>
		</div>
		{#if !android}
			<form class="direct" onsubmit={e => (e.preventDefault(), void addPath("folder"))}>
				<TextField label={t("music.path")} bind:value={path} placeholder={t("music.pathHint")} />
				<div class="actions">
					<Button type="submit" disabled={!typedPath}>{t("music.addFolder")}</Button>
					<Button disabled={!typedPath} onclick={() => addPath("file")}>{t("music.addFile")}</Button>
				</div>
			</form>
		{/if}
		{#if music.folders.length}
			<ul class="sc-rows" aria-label={t("music.view.folders")}>
				{#each music.folders as folder (folder.id)}
					{@const scanning = music.scanningFolders.includes(folder.id)}
					<li class="line">
						<Icon name="folder" />
						<div class="text">
							<b>{folder.name}</b>
							<small title={folder.pathOrUri}>{folder.pathOrUri}</small>
						</div>
						<span class="badge">{t("music.trackCount", { count: String(countOf(folder.id)) })}</span>
						{#if folder.recursive}<span class="badge">{t("music.recursive")}</span>{/if}
						{#if scanning}
							<Button onclick={() => music.cancelScan(folder.id)}>{t("music.cancelScan")}</Button>
						{:else}
							<Button onclick={() => music.rescanFolder(folder.id)}>{t("music.rescan")}</Button>
						{/if}
						<IconButton icon="trash" label={t("music.removeFolder", { name: folder.name })} onclick={() => music.removeFolder(folder.id)} />
					</li>
				{/each}
			</ul>
		{:else}
			<EmptyState icon="folder" title={t("music.emptyFolders")} body={t("music.emptyFoldersBody")} />
		{/if}
	{:else if view === "youtube"}
		{#if browser}
			<div class="notice" role="status"><p>{t("music.browserOnly")}</p></div>
		{:else if !settings.allowYoutubeEmbed}
			<div class="notice" role="status"><p>{t("music.ytOff")}</p><Button onclick={() => app.change({ music: { ...settings, allowYoutubeEmbed: true } })}>{t("music.allowYoutube")}</Button></div>
		{/if}
		<form class="direct" onsubmit={addYoutube}>
			<TextField label={t("music.ytUrl")} bind:value={url} placeholder="https://www.youtube.com/watch?v=..." />
			<p class="preview" class:wrong={url.trim() && !parsed} role="status">
				{#if parsed}{t("music.ytPreview", { id: parsed.videoId, start: parsed.startSeconds === null ? "0:00" : formatDuration(parsed.startSeconds) })}{:else if url.trim()}{t("music.ytInvalid")}{:else}{t("music.ytHint")}{/if}
			</p>
			<TextField label={t("music.titleOptional")} bind:value={ytTitle} maxlength={120} />
			<div class="actions"><Button look="primary" type="submit" disabled={!parsed}><Icon name="plus" small />{t("music.addYoutube")}</Button></div>
		</form>
	{:else if list}
		{@const others = music.tracks.filter(track => !list.trackIds.includes(track.id))}
		<div class="head">
			<IconButton icon="back" label={t("music.toPlaylists")} onclick={() => (openList = null)} />
			<h2>{list.name} <small>{list.trackIds.length}</small></h2>
			<IconButton icon="play" label={t("music.playOf", { title: list.name })} disabled={disguised || !list.trackIds.length} onclick={() => music.playPlaylist(list.id)} />
		</div>
		{#if others.length}
			<Select label={t("music.addTrack")} value="" options={[{ value: "", label: t("music.addTrack") }, ...others.map(track => ({ value: track.id, label: track.title }))]} onchange={id => id && addTo(list, id)} />
		{/if}
		{#if list.trackIds.length}
			<ol class="sc-rows" aria-label={list.name}>
				{#each list.trackIds as id, i (`${id}:${i}`)}
					{@const track = trackOf(id)}
					<li class="line">
						<IconButton icon="play" label={t("music.playOf", { title: track?.title ?? id })} disabled={disguised || !track?.available} onclick={() => music.playPlaylist(list.id, id)} />
						<div class="text"><b>{track?.title ?? t("music.unavailable")}</b></div>
						<IconButton icon="up" label={t("music.moveUp")} disabled={i === 0} onclick={() => move(list, i, -1)} />
						<IconButton icon="down" label={t("music.moveDown")} disabled={i === list.trackIds.length - 1} onclick={() => move(list, i, 1)} />
						<IconButton icon="close" label={t("music.removeFromList")} onclick={() => without(list, i)} />
					</li>
				{/each}
			</ol>
		{:else}
			<EmptyState icon="music" title={t("music.emptyPlaylist")} />
		{/if}
	{:else}
		<div class="actions"><Button onclick={() => (naming = { playlist: null, trackIds: [] })}><Icon name="plus" small />{t("music.newPlaylist")}</Button></div>
		{#if music.playlists.length}
			<ul class="sc-rows" aria-label={t("music.view.playlists")}>
				{#each music.playlists as playlist (playlist.id)}
					<li class="line">
						<IconButton icon="play" label={t("music.playOf", { title: playlist.name })} disabled={disguised || !playlist.trackIds.length} onclick={() => music.playPlaylist(playlist.id)} />
						<button type="button" class="open" onclick={() => (openList = playlist.id)}><b>{playlist.name}</b><small>{t("music.trackCount", { count: String(playlist.trackIds.length) })}</small></button>
						<Menu
							label={t("music.playlistMenu", { name: playlist.name })}
							items={[
								{ label: t("music.rename"), icon: "edit", run: () => (naming = { playlist, trackIds: playlist.trackIds }) },
								{ label: t("music.remove"), icon: "trash", danger: true, separated: true, run: () => void music.removePlaylist(playlist.id) },
							]}
						/>
					</li>
				{/each}
			</ul>
		{:else}
			<EmptyState icon="music" title={t("music.emptyPlaylists")} />
		{/if}
	{/if}
</div>

{#if editing}
	<Dialog title={t("music.edit")} onclose={() => (editing = null)}>
		<form class="direct" onsubmit={e => (e.preventDefault(), void saveEdit())}>
			<TextField label={t("music.title")} bind:value={fields.title} maxlength={120} />
			<TextField label={t("music.artist")} bind:value={fields.artist} maxlength={120} />
			<TextField label={t("music.tags")} bind:value={fields.tags} placeholder={t("music.tagsHint")} />
			<div class="actions end"><Button onclick={() => (editing = null)}>{t("common.cancel")}</Button><Button look="primary" type="submit" disabled={!fields.title.trim()}>{t("common.save")}</Button></div>
		</form>
	</Dialog>
{/if}
{#if naming}
	<NameDialog title={t(naming.playlist ? "music.rename" : "music.newPlaylist")} label={t("music.playlistName")} value={naming.playlist?.name ?? ""} onsave={named} onclose={() => (naming = null)} />
{/if}

<style>
	.music {
		display: flex;
		flex-direction: column;
		gap: var(--space-12);
		padding-top: var(--space-12);
	}
	.music > :global(.options) {
		align-self: flex-start;
	}
	ul,
	ol {
		margin-block: 0;
		padding-block: 0;
		list-style: none;
	}
	.line {
		display: flex;
		flex-wrap: wrap;
		align-items: center;
		gap: var(--space-4) var(--space-8);
		min-width: 0;
		min-height: var(--height-setting);
		padding-block: var(--space-4);
	}
	.text,
	.open {
		display: flex;
		flex: 1 1 var(--width-cell);
		flex-direction: column;
		min-width: 0;
	}
	.open {
		align-items: flex-start;
		align-self: stretch;
		justify-content: center;
		text-align: left;
	}
	b,
	small {
		max-width: 100%;
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
	}
	b {
		font: var(--text-body-medium);
	}
	small {
		color: var(--color-text-soft);
		font: var(--text-caption);
	}
	.badge {
		display: inline-flex;
		flex-shrink: 0;
		align-items: center;
		gap: var(--space-4);
		min-height: var(--height-badge);
		padding: 0 var(--space-6);
		border-radius: var(--radius-badge);
		background-color: var(--color-accent-soft);
		color: var(--color-text);
		font: var(--text-caption-medium);
		white-space: nowrap;
	}
	.badge.warn {
		background-color: var(--color-danger-soft);
		color: var(--color-danger-text);
	}
	.notice {
		display: flex;
		flex-wrap: wrap;
		align-items: center;
		justify-content: space-between;
		gap: var(--space-8) var(--space-12);
		padding: var(--space-10) var(--space-12);
		border-radius: var(--radius-card);
		background-color: var(--color-accent-soft);
		font: var(--text-body);
	}
	.actions {
		display: flex;
		flex-wrap: wrap;
		gap: var(--space-8);
	}
	.end {
		justify-content: flex-end;
	}
	.direct {
		display: flex;
		flex-direction: column;
		gap: var(--space-10);
	}
	.preview {
		color: var(--color-text-soft);
		font: var(--text-caption);
	}
	.preview.wrong {
		color: var(--color-danger-text);
	}
	.head {
		display: flex;
		align-items: center;
		gap: var(--space-8);
	}
	h2 {
		flex: 1;
		min-width: 0;
		font: var(--text-body-strong);
	}
</style>
