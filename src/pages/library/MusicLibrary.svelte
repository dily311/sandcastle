<script lang="ts">
	import type { MusicPlaylistV1 as Playlist, MusicTrackV1_Serialize as Track } from "$/lib/bindings";
	import { fileNameOf, type Song } from "$/app/music";
	import { artOf, creditsOf } from "$/app/music.svelte";
	import { MUSIC } from "$/app/router.svelte";
	import { useApp } from "$/app/state.svelte";
	import { t } from "$/i18n/index.svelte";
	import AlbumArt from "$/ui/AlbumArt.svelte";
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
	import YoutubeDialog from "./YoutubeDialog.svelte";

	const app = useApp();
	const music = app.music;
	const disguised = $derived(!!app.notify?.disguiseMode);
	$effect(() => void music.refresh());

	const views = ["tracks", "playlists"] as const;
	let view = $state<(typeof views)[number]>("tracks");

	let query = $state("");
	let source = $state<"all" | "local" | "youtube">("all");
	const isYoutube = (track: Track) => track.source.kind === "youtube";
	const shown = $derived.by(() => {
		const words = query.trim().toLocaleLowerCase();
		return music.songs.filter(({ track }) => {
			if (source !== "all" && isYoutube(track) !== (source === "youtube")) return false;
			return !words || [track.title, track.artist, track.album ?? "", ...track.tags].some(x => x.toLocaleLowerCase().includes(words));
		});
	});
	const missing = $derived(music.tracks.filter(track => !track.available).length);
	const playable = $derived(shown.filter(({ track }) => track.available).map(({ track }) => track.id));

	let editing = $state.raw<Song | null>(null);
	let fields = $state({ title: "", artist: "", album: "", tags: "" });
	function edit(song: Song) {
		const { track } = song;
		editing = song;
		fields = { title: track.title, artist: track.artist, album: track.album ?? "", tags: track.tags.join(", ") };
	}
	async function saveEdit() {
		if (!editing || !fields.title.trim()) return;
		const tags = [...new Set(fields.tags.split(",").map(tag => tag.trim()).filter(Boolean))];
		// Every file of it, or they would part into two songs.
		for (const { id } of editing.copies) if (!(await music.updateTrack(id, fields.title.trim(), fields.artist.trim(), fields.album.trim(), tags))) return;
		editing = null;
	}

	/** What a new playlist starts with, while its name is asked. */
	let naming = $state.raw<{ playlist: Playlist | null; trackIds: string[] } | null>(null);
	async function named(name: string) {
		const asked = naming;
		naming = null;
		if (asked) await music.upsertPlaylist(asked.playlist?.id ?? null, name, asked.playlist?.trackIds ?? asked.trackIds);
	}
	const addTo = (playlist: Playlist, trackId: string) => (playlist.trackIds.includes(trackId) ? null : music.upsertPlaylist(playlist.id, playlist.name, [...playlist.trackIds, trackId]));
	const holds = ({ trackIds }: Playlist, { copies }: Song) => copies.some(({ id }) => trackIds.includes(id));
	async function remove({ copies }: Song) {
		for (const { id } of copies) await music.removeTrack(id);
	}
	function trackMenu(song: Song): MenuItem[] {
		const { track } = song;
		return [
			{ label: t("music.edit"), icon: "edit", run: () => edit(song) },
			{
				label: t("music.addToPlaylist"),
				icon: "plus",
				items: [...music.playlists.map(playlist => ({ label: playlist.name, checked: holds(playlist, song), run: () => void (holds(playlist, song) || addTo(playlist, track.id)) })), { label: t("music.newPlaylist"), icon: "plus" as const, separated: music.playlists.length > 0, run: () => (naming = { playlist: null, trackIds: [track.id] }) }],
			},
			{ label: t("music.remove"), icon: "trash", danger: true, separated: true, run: () => void remove(song) },
		];
	}

	let linking = $state(false);
	const adds = $derived<MenuItem[]>([
		{ label: t("music.upload"), icon: "music", run: () => void music.pickFiles() },
		{ label: t("music.addYoutubeTitle"), icon: "youtube", run: () => void (linking = true) },
		{ label: t("music.setFolder"), icon: "folder", separated: true, run: () => app.router.go({ page: "settings", tab: "chat", item: MUSIC }) },
	]);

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
		<ListTools search={t("music.searchTracks")} bind:query changed={source !== "all"} onreset={() => (source = "all")} settings={[{ id: "source", icon: "filter", label: t("music.source"), choices: (["all", "local", "youtube"] as const).map(value => ({ label: t(`music.source.${value}`), checked: source === value, pick: () => (source = value) })) }]}>
			{#snippet end()}<Menu icon="plus" label={t("music.add")} items={adds} />{/snippet}
		</ListTools>
		{#if missing}
			<div class="notice" role="status"><p>{t("music.missingCount", { count: String(missing) })}</p><Button onclick={() => music.pruneMissing()}><Icon name="trash" small />{t("music.prune")}</Button></div>
		{/if}
		{#if shown.length}
			<ul class="sc-rows" aria-label={t("music.view.tracks")}>
				{#each shown as song (song.track.id)}
					{@const { track, copies } = song}
					<li class="line">
						<AlbumArt of={artOf(track)} />
						<div class="text">
							<b>{track.title}</b>
							{#if creditsOf(track) || track.tags.length}<small>{[creditsOf(track), ...track.tags.map(tag => `#${tag}`)].filter(Boolean).join(" · ")}</small>{/if}
						</div>
						{#if copies.length > 1}<span class="badge" title={copies.map(fileNameOf).join("\n")}>{t("music.copies", { count: String(copies.length) })}</span>{/if}
						{#if isYoutube(track)}<span class="badge"><Icon name="youtube" small />YouTube</span>{/if}
						{#if !track.available}<span class="badge warn">{t("music.unavailable")}</span>{/if}
						<IconButton icon="play" label={t("music.playOf", { title: track.title })} disabled={disguised || !track.available} onclick={() => music.playTrack(track.id, playable)} />
						<Menu label={t("music.trackMenu", { title: track.title })} items={trackMenu(song)} />
					</li>
				{/each}
			</ul>
		{:else if music.tracks.length}
			<EmptyState icon="search" title={t("common.noMatch")} />
		{:else}
			<EmptyState icon="music" title={t("music.emptyTracks")} body={t("music.emptyTracksBody")} />
		{/if}
	{:else if list}
		{@const others = music.songs.filter(song => !holds(list, song)).map(({ track }) => track)}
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
						<AlbumArt of={track ? artOf(track) : null} />
						<div class="text"><b>{track?.title ?? t("music.unavailable")}</b>{#if track && creditsOf(track)}<small>{creditsOf(track)}</small>{/if}</div>
						<IconButton icon="play" label={t("music.playOf", { title: track?.title ?? id })} disabled={disguised || !track?.available} onclick={() => music.playPlaylist(list.id, id)} />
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
						<button type="button" class="open" onclick={() => (openList = playlist.id)}><b>{playlist.name}</b><small>{t("music.trackCount", { count: String(playlist.trackIds.length) })}</small></button>
						<IconButton icon="play" label={t("music.playOf", { title: playlist.name })} disabled={disguised || !playlist.trackIds.length} onclick={() => music.playPlaylist(playlist.id)} />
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
			<TextField label={t("music.album")} bind:value={fields.album} maxlength={120} />
			<TextField label={t("music.tags")} bind:value={fields.tags} placeholder={t("music.tagsHint")} />
			<div class="actions end"><Button onclick={() => (editing = null)}>{t("common.cancel")}</Button><Button look="primary" type="submit" disabled={!fields.title.trim()}>{t("common.save")}</Button></div>
		</form>
	</Dialog>
{/if}
{#if linking}<YoutubeDialog onclose={() => (linking = false)} />{/if}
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
		--color-input: var(--color-input-card);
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
