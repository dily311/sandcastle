<script lang="ts">
	import { platformOf } from "$/app/music";
	import { useApp } from "$/app/state.svelte";
	import { t } from "$/i18n/index.svelte";
	import Button from "$/ui/Button.svelte";
	import Icon from "$/ui/Icon.svelte";
	import IconButton from "$/ui/IconButton.svelte";
	import TextField from "$/ui/TextField.svelte";
	import Row from "./Row.svelte";

	/** Where the music of this device lies. The player and the music of stories choose from what is there. */
	const { music } = useApp();
	const android = platformOf() === "android";
	let path = $state("");
	const typed = $derived(path.trim().replace(/^"(.*)"$/, "$1").trim());
	$effect(() => void music.refresh());
	const countOf = (id: string) => music.songs.filter(({ copies }) => copies.some(({ source }) => (source.kind === "local_folder_file" || source.kind === "android_saf_folder_file") && source.folderId === id)).length;
	async function add(e: SubmitEvent) {
		e.preventDefault();
		if (typed && (await music.addFolder(typed))) path = "";
	}
</script>

<Row label={t("music.folders")} help={t("music.foldersHelp")}><Button onclick={() => music.pickFolder(true)}><Icon name="folder" small />{t("music.pickFolder")}</Button></Row>
{#if !android}
	<form onsubmit={add}><TextField label={t("music.path")} bare bind:value={path} placeholder={t("music.pathHint")} /><Button type="submit" disabled={!typed}>{t("story.add")}</Button></form>
{/if}
{#if music.folders.length}
	<ul aria-label={t("music.folders")}>
		{#each music.folders as folder (folder.id)}
			<li>
				<Icon name="folder" />
				<span><b>{folder.name}</b><small title={folder.pathOrUri}>{t("music.trackCount", { count: String(countOf(folder.id)) })} · {folder.pathOrUri}</small></span>
				{#if music.scanningFolders.includes(folder.id)}<Button onclick={() => music.cancelScan(folder.id)}>{t("music.cancelScan")}</Button>
				{:else}<IconButton icon="refresh" label={t("music.rescanOf", { name: folder.name })} onclick={() => music.rescanFolder(folder.id)} />{/if}
				<IconButton icon="close" label={t("music.removeFolder", { name: folder.name })} onclick={() => music.removeFolder(folder.id)} />
			</li>
		{/each}
	</ul>
{/if}

<style>
	form {
		display: grid;
		grid-template-columns: minmax(0, 1fr) auto;
		align-items: center;
		gap: var(--space-8);
		padding-bottom: var(--space-12);
	}
	ul {
		margin: 0;
		padding: 0 0 var(--space-8);
		list-style: none;
	}
	li {
		display: flex;
		align-items: center;
		gap: var(--space-8);
		min-height: var(--height-item);
	}
	span {
		display: flex;
		flex: 1;
		flex-direction: column;
		min-width: 0;
	}
	b {
		font: var(--text-body-medium);
	}
	small {
		overflow: hidden;
		color: var(--color-text-soft);
		font: var(--text-caption);
		text-overflow: ellipsis;
		white-space: nowrap;
	}
</style>
