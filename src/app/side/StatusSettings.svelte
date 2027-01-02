<script lang="ts">
	import type { BlobRecordV1_Serialize as BlobRecordV1, PersonRecordV1_Serialize as Person, StoryRecordV1_Serialize as Story } from "$/lib/bindings";
	import { t } from "$/i18n/index.svelte";
	import Button from "$/ui/Button.svelte";
	import Heading from "$/ui/Heading.svelte";
	import Dialog from "$/ui/Dialog.svelte";
	import IconButton from "$/ui/IconButton.svelte";
	import Select from "$/ui/Select.svelte";
	import Switch from "$/ui/Switch.svelte";
	import TextField from "$/ui/TextField.svelte";
	import Picture from "$/ui/Picture.svelte";
	import { showError } from "$/ui/notices.svelte";
	import { hostIdOf, parse } from "../people";
	import { useApp } from "../state.svelte";
	import { applicableStatusPanels, singleStatusCharacter, statusConfigFor, statusDisplaysOf, statusPanelsFor, statusPlaces, type StatusDisplay } from "../statusDisplays";
	import StatusGlyph from "../StatusGlyph.svelte";
	import RegexBridgeDialog from "./RegexBridgeDialog.svelte";
	import { scriptsOf } from "./regexes";

	let { story, person }: { story?: Story; person?: Person } = $props();
	const app = useApp();
	const config = $derived(story ? statusConfigFor(app, story) : { legacy: false, inherited: false, entries: statusDisplaysOf(person!) ?? [] });
	const panels = $derived(story ? statusPanelsFor(app, story) : applicableStatusPanels(app.library.all("status_panel"), [person!.id]));
	const owners = $derived(story ? [...app.castOf(story.id), ...[hostIdOf(story)].filter((id): id is string => id !== null)] : [person!.id]);
	const regexes = $derived(app.library.all("regex").filter(item => item.scope === "global" || (item.scope === "character" && !!item.scopeId && owners.includes(item.scopeId)) || (item.scope === "story" && !!story && item.scopeId === story.id)));
	const selected = $derived(config.entries.filter(d => panels.some(p => p.id === d.panelId)));
	const eligible = $derived(story && singleStatusCharacter(app, story));
	let converting = $state<{ itemId: string; scriptIndex: number } | null>(null);
	let picking = $state<string | null>(null);
	let images = $state.raw<BlobRecordV1[] | null>(null);
	let most = $state(40);
	let imageTurn = 0;
	const read = () => story ? statusConfigFor(app, app.story(story.id) ?? story).entries : statusDisplaysOf(app.person(person!.id) ?? person!) ?? [];
	function save(next: StatusDisplay[] | "character") {
		if (story) return app.patchStoryMeta(story.id, { statusDisplays: next });
		const current = app.person(person!.id) ?? person!;
		return app.savePerson(current.id, { metaJson: JSON.stringify({ ...parse(current.metaJson), statusDisplays: next }) });
	}
	function toggle(panelId: string, on: boolean) {
		const current = read().filter(d => panels.some(p => p.id === d.panelId) && d.panelId !== panelId);
		return save(on ? [...current, { panelId, place: "top" }] : current);
	}
	function patch(panelId: string, change: Partial<StatusDisplay>) {
		return save(read().filter(d => panels.some(p => p.id === d.panelId)).map(d => d.panelId === panelId ? { ...d, ...change } : d));
	}
	async function chooseImage(panelId: string) {
		picking = panelId;
		images = null;
		most = 40;
		const turn = ++imageTurn;
		try {
			const kept = await app.commands.blobListImagesV1();
			if (turn === imageTurn && picking === panelId) images = kept;
		} catch (error) {
			if (turn === imageTurn && picking === panelId) showError(t("error.load"), error);
		}
	}
	function closeImages() { imageTurn++; picking = null; }
	function useImage(sha256: string) {
		if (!picking || !images?.some(image => image.sha256 === sha256)) return;
		void patch(picking, { blobSha256: sha256, emoji: undefined });
		closeImages();
	}
</script>

<section class="status-config" class:story-config={!!story} aria-label={t("statusConfig.title")}>
	{#if person}<Heading title={t("statusConfig.title")} />{:else}<h2>{t("statusConfig.title")}</h2>{/if}
	{#if story && config.legacy}<p class="note">{t("statusConfig.legacy")}</p>{/if}
	{#if story && config.inherited}<p class="note">{t("statusConfig.inherited")}</p>{/if}
	{#if person}<p class="note">{t("statusConfig.characterHelp")}</p>{/if}
	<div class="actions">
		{#if eligible}<Button onclick={() => save("character")}>{t("statusConfig.useCharacter")}</Button>{/if}
		<Button onclick={() => save([])}>{t("statusConfig.hideAll")}</Button>
	</div>
	{#each panels as panel (panel.id)}
		{@const display = selected.find(d => d.panelId === panel.id)}
		<div class="item">
			<div class="line"><b>{panel.name}</b><Switch label={t("statusConfig.select", { name: panel.name })} checked={!!display} onchange={on => toggle(panel.id, on)} /></div>
			{#if display}
				<div class="line"><span>{t("statusConfig.place")}</span><Select label={t("statusConfig.placeOf", { name: panel.name })} value={display.place} options={statusPlaces.map(value => ({ value, label: t(`statusConfig.${value}`) }))} onchange={place => patch(panel.id, { place })} /></div>
				<div class="line"><StatusGlyph {display} /><div class="emoji"><TextField label={t("statusConfig.emojiOf", { name: panel.name })} bare value={display.emoji ?? ""} maxlength={16} placeholder={t("statusConfig.emoji")} onchange={e => patch(panel.id, { emoji: e.currentTarget.value.trim() || undefined, blobSha256: undefined })} /></div><IconButton icon="image" label={t("statusConfig.imageOf", { name: panel.name })} onclick={() => chooseImage(panel.id)} /><IconButton icon="close" label={t("statusConfig.clearOf", { name: panel.name })} onclick={() => patch(panel.id, { emoji: undefined, blobSha256: undefined })} /></div>
			{/if}
		</div>
	{:else}<p class="note">{t("statusConfig.noPanels")}</p>{/each}
	{#if regexes.length}
		<details><summary>{t("statusConfig.convert")}</summary>
			{#each regexes as item (item.id)}{#each scriptsOf(item) as script, scriptIndex (scriptIndex)}<Button onclick={() => (converting = { itemId: item.id, scriptIndex })}>{script.scriptName || item.name}</Button>{/each}{/each}
		</details>
	{:else}<Button onclick={() => app.router.go({ page: "settings", tab: "regex" })}>{t("statusConfig.convert")}</Button>{/if}
</section>
{#if converting}<RegexBridgeDialog itemId={converting.itemId} scriptIndex={converting.scriptIndex} onclose={() => (converting = null)} />{/if}
{#if picking}
	<Dialog title={t("statusConfig.chooseImage")} onclose={closeImages}>
		{#if images?.length}
			<div class="images">{#each images.slice(0, most) as image (image.sha256)}<button type="button" aria-label={t("statusConfig.pickImage", { name: image.sha256.slice(0, 12) })} onclick={() => useImage(image.sha256)}><Picture sha256={image.sha256} thumbnail lazy /></button>{/each}</div>
			{#if images.length > most}<Button onclick={() => (most += 40)}>{t("memory.rest", { count: String(images.length - most) })}</Button>{/if}
		{:else if images}<p class="note">{t("statusConfig.noImages")}</p>{/if}
	</Dialog>
{/if}
<style>
	.story-config { font: var(--text-body); }
	.story-config h2 { font: var(--text-body-strong); }
	.story-config .note { font: var(--text-caption); color: var(--color-text-soft); }
	.status-config, .item { display: flex; flex-direction: column; gap: var(--space-8); min-width: 0; }
	.item { padding: var(--space-8); border-radius: var(--radius-control); background-color: var(--color-card); }
	.line, .actions { display: flex; flex-wrap: wrap; align-items: center; justify-content: space-between; gap: var(--space-6); }
	.emoji { flex: 1; min-width: 0; }
	.images { display: grid; grid-template-columns: repeat(auto-fill,minmax(var(--height-bar),1fr)); gap: var(--space-8); }
	.images button { aspect-ratio: 1; overflow: hidden; border-radius: var(--radius-control); background-color: var(--color-card); }
	.images button :global(img) { width: 100%; height: 100%; object-fit: cover; }
	details > :global(button) { margin: var(--space-4); }
</style>
