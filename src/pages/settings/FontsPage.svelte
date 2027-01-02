<script lang="ts">
	import type { LibraryItemV1_Serialize as Item } from "$/lib/bindings";
	import { drop } from "$/app/drop";
	import { pick, stage } from "$/app/files";
	import { useApp } from "$/app/state.svelte";
	import { t } from "$/i18n/index.svelte";
	import Button from "$/ui/Button.svelte";
	import Icon from "$/ui/Icon.svelte";
	import IconButton from "$/ui/IconButton.svelte";
	import { showError, showInfo } from "$/ui/notices.svelte";
	import TextField from "$/ui/TextField.svelte";
	import Group from "./Group.svelte";
	import Section from "./Section.svelte";

	const app = useApp();
	const { commands, library } = app;
	const places = ["appFontId", "textFontId", "monoFontId"] as const;
	const fonts = $derived(library.all("font"));
	let busy = $state(false);
	let googleUrl = $state("");
	let downloading = $state(false);

	$effect(() => void library.load().catch(error => showError(t("error.load"), error)));

	const ACCEPT = ".ttf,.otf,.woff,.woff2,.zip";

	async function addFiles(given?: File[]) {
		const files = given ?? (await pick(ACCEPT, true));
		if (!files.length) return;
		busy = true;
		try {
			const paths: string[] = [];
			for (const file of files) paths.push(await stage(commands, file));
			await commands.fontImportV1(paths);
			await library.load();
			showInfo(t("fonts.googleAdded"));
		} catch (error) {
			showError(t("fonts.failed"), error);
		} finally {
			busy = false;
		}
	}

	async function addGoogle(e: SubmitEvent) {
		e.preventDefault();
		const url = googleUrl.trim();
		if (!url || downloading) return;
		downloading = true;
		try {
			await commands.fontImportGoogleV1(url);
			await library.load();
			googleUrl = "";
			showInfo(t("fonts.googleAdded"));
		} catch (error) {
			showError(t("fonts.failed"), error);
		} finally {
			downloading = false;
		}
	}

	async function remove(font: Item) {
		for (const place of places) if (app.settings?.[place] === font.id) await app.change({ [place]: "" });
		await library.remove(font.id);
	}
</script>

<Section title={t("fonts.manage")} drop={drop(ACCEPT, addFiles, { over: "[data-region=main]" })}>
	<Group title={t("fonts.googleTitle")}>
		<form class="google" onsubmit={addGoogle}>
			<div class="google-row">
				<TextField label={t("fonts.googleUrl")} bare placeholder={t("fonts.googlePlaceholder")} bind:value={googleUrl} />
				<Button look="primary" type="submit" disabled={!googleUrl.trim() || downloading}>{t(downloading ? "fonts.googleDownloading" : "fonts.googleDownload")}</Button>
			</div>
			<p class="note">{t("fonts.googleHelp")}</p>
		</form>
	</Group>

	<Group title={t("fonts.add")}>
		<button type="button" class="dropzone" disabled={busy} onclick={() => addFiles()}>
			<Icon name="plus" small />
			<span>{t(busy ? "people.importing" : "fonts.dropHint")}</span>
		</button>
	</Group>

	<Group title={t("fonts.installed")}>
		{#if fonts.length}
			<ul class="list">
				{#each fonts as font (font.id)}
					<li>
						<span class="name">{font.name}</span>
						<IconButton icon="trash" label={t("side.delete", { name: font.name })} onclick={() => remove(font)} />
					</li>
				{/each}
			</ul>
		{:else}
			<p class="empty">{t("fonts.empty")}</p>
		{/if}
	</Group>
</Section>

<style>
	.google {
		display: flex;
		flex-direction: column;
		gap: var(--space-8);
		padding: var(--space-12) 0;
	}
	.google-row {
		display: flex;
		align-items: center;
		gap: var(--space-8);
	}
	.google-row > :global(label) {
		flex: 1;
		min-width: 0;
	}
	.note,
	.empty {
		color: var(--color-text-soft);
		font: var(--text-caption);
	}
	.empty {
		padding: var(--space-12) 0;
	}
	.dropzone {
		display: flex;
		align-items: center;
		justify-content: center;
		gap: var(--space-8);
		width: 100%;
		margin: var(--space-8) 0;
		padding: var(--space-16);
		border: var(--stroke-thin) dashed var(--color-line-strong);
		border-radius: var(--radius-control);
		background: transparent;
		color: var(--color-text-soft);
		font: var(--text-caption);
		cursor: pointer;
	}
	.dropzone:hover,
	.dropzone:focus-visible {
		border-color: var(--color-accent);
		color: var(--color-text);
	}
	.list {
		margin: 0;
		padding: 0;
		list-style: none;
	}
	li {
		display: flex;
		align-items: center;
		justify-content: space-between;
		gap: var(--space-8);
		min-height: var(--height-setting);
		padding: var(--space-4) 0;
		font: var(--text-body);
	}
	li + li {
		border-top: var(--stroke-thin) solid var(--color-line);
	}
	.name {
		flex: 1;
		min-width: 0;
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
	}
</style>
