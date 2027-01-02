<script lang="ts">
	import { t } from "$/i18n/index.svelte";
	import { useApp } from "../state.svelte";
	import Button from "$/ui/Button.svelte";
	import Dialog from "$/ui/Dialog.svelte";
	import IconButton from "$/ui/IconButton.svelte";
	import NameDialog from "$/ui/NameDialog.svelte";
	import Select from "$/ui/Select.svelte";
	import { showError } from "$/ui/notices.svelte";
	import { creditsOf } from "../music.svelte";

	let { onclose }: { onclose: () => void } = $props();
	const app = useApp();
	const { music } = app;
	const commands = app.transport.commands;
	const tracks = $derived(music.tracks.filter(track => track.purpose !== "music"));
	const personal = $derived(music.tracks.filter(track => track.purpose === "music"));
	const lists = $derived(music.playlists.filter(list => list.purpose !== "music"));
	const personalLists = $derived(music.playlists.filter(list => list.purpose === "music"));
	let busy = $state(false);
	let naming = $state(false);
	let selected = $state<string | null>(null);
	const list = $derived(lists.find(p => p.id === selected && p.purpose === "bgm"));
	async function change(action: () => Promise<unknown>) {
		if (busy) return;
		busy = true;
		try { await action(); await music.refresh(); }
		catch (error) { showError(t("error.save"), error); }
		finally { busy = false; }
	}
	const adopt = (trackId: string, playlistId: string) => change(() => commands.musicBgmAdoptV1(trackId ? [trackId] : [], playlistId ? [playlistId] : []));
	async function named(name: string) {
		await change(async () => {
			const made = await commands.musicBgmPlaylistUpsertV1(null, name, []);
			selected = made.id;
			naming = false;
		});
	}
	const saveList = (trackIds: string[]) => list && change(() => commands.musicBgmPlaylistUpsertV1(list.id, list.name, trackIds));
</script>

<Dialog title={t("bgm.catalog")} {onclose}>
	<div class="catalog">
		<p class="note">{t("bgm.localOnly")}</p>
		<div><Button disabled={busy} onclick={() => change(() => commands.musicBgmPickFilesV1())}>{t("bgm.import")}</Button>{#if music.origin === "preview"}<Button onclick={music.stopPreview}>{t("bgm.stopPreview")}</Button>{/if}</div>
		{#if personal.length}<Select label={t("bgm.adoptTrack")} value="" options={[{ value: "", label: t("bgm.adoptTrack") }, ...personal.map(track => ({ value: track.id, label: track.title }))]} onchange={id => id && adopt(id, "")} />{/if}
		<h3>{t("music.view.tracks")}</h3>
		{#each tracks as track (track.id)}
			<div class="row"><span>{track.title}{#if creditsOf(track)} · {creditsOf(track)}{/if}</span><IconButton icon="play" label={t("music.playOf", { title: track.title })} disabled={music.manualActive || !track.available} onclick={() => music.previewTrack(track.id)} /></div>
		{:else}<p class="note">{t("bgm.noMusic")}</p>{/each}
		<h3>{t("music.view.playlists")}</h3>
		<div><Button disabled={busy} onclick={() => (naming = true)}>{t("music.newPlaylist")}</Button></div>
		{#if personalLists.length}<Select label={t("bgm.adoptPlaylist")} value="" options={[{ value: "", label: t("bgm.adoptPlaylist") }, ...personalLists.map(p => ({ value: p.id, label: p.name }))]} onchange={id => id && adopt("", id)} />{/if}
		{#each lists as playlist (playlist.id)}
			<div class="row">
				{#if playlist.purpose === "bgm"}<Button onclick={() => (selected = selected === playlist.id ? null : playlist.id)}>{playlist.name}</Button>{:else}<span>{playlist.name}</span>{/if}
				<IconButton icon="play" label={t("music.playOf", { title: playlist.name })} disabled={music.manualActive || !playlist.trackIds.length} onclick={() => music.previewPlaylist(playlist.id)} />
			</div>
		{/each}
		{#if list}
			<Select label={t("music.addTrack")} value="" options={[{ value: "", label: t("music.addTrack") }, ...tracks.filter(track => !list.trackIds.includes(track.id)).map(track => ({ value: track.id, label: track.title }))]} onchange={id => id && saveList([...list.trackIds, id])} />
			{#each list.trackIds as id, i (`${id}:${i}`)}
				<div class="row"><span>{tracks.find(track => track.id === id)?.title ?? t("music.unavailable")}</span><IconButton icon="close" label={t("music.removeFromList")} onclick={() => saveList(list.trackIds.filter((_, index) => index !== i))} /></div>
			{/each}
		{/if}
	</div>
</Dialog>

{#if naming}<NameDialog title={t("music.newPlaylist")} label={t("music.playlistName")} value="" onsave={named} onclose={() => (naming = false)} />{/if}

<style>
	.catalog {
		display: flex;
		flex-direction: column;
		gap: var(--space-8);
	}
	.row {
		display: flex;
		align-items: center;
		justify-content: space-between;
		gap: var(--space-8);
	}
	.note {
		color: var(--color-text-soft);
		font: var(--text-caption);
	}
</style>
