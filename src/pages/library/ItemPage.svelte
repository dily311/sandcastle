<script lang="ts">
	import type { LibraryItemV1_Serialize as Item } from "$/lib/bindings";
	import { useApp } from "$/app/state.svelte";
	import LoreBook from "$/app/side/LoreBook.svelte";
	import Panel from "$/app/side/Panel.svelte";
	import PresetEditor from "$/app/side/PresetEditor.svelte";
	import RegexDialog from "$/app/side/RegexDialog.svelte";
	import RegexGroup from "$/app/side/RegexGroup.svelte";
	import { blank, scriptsOf } from "$/app/side/regexes";
	import { t } from "$/i18n/index.svelte";
	import Button from "$/ui/Button.svelte";
	import Icon from "$/ui/Icon.svelte";
	import Menu, { type MenuItem } from "$/ui/Menu.svelte";
	import TextField from "$/ui/TextField.svelte";
	import CardEditor from "./CardEditor.svelte";
	import PanelEditor from "./PanelEditor.svelte";
	import QuickReplyEditor from "./QuickReplyEditor.svelte";
	import StickerEditor from "./StickerEditor.svelte";

	let { item, items }: { item: Item; items: MenuItem[] } = $props();
	const { library } = useApp();
	let query = $state("");
	let adding = $state(false);
</script>

<article>
	<header><h2>{item.name}</h2><Menu icon="dots" label={t("stories.menu", { title: item.name })} {items} /></header>
	{#if item.kind === "preset"}
		<p>{t("side.presetShared")}</p>
		<div class="sheet"><Panel><PresetEditor preset={item} /></Panel></div>
	{:else if item.kind === "lorebook"}
		<TextField label={t("lore.search")} bare type="search" placeholder={t("lore.search")} bind:value={query} />
		<div class="lore"><LoreBook book={item} words={query.trim().toLocaleLowerCase()} /></div>
	{:else if item.kind === "regex"}
		<p>{t("library.regexHelp")}</p>
		<div class="sheet"><Panel><RegexGroup name={item.name} items={[item]} /><Button onclick={() => (adding = true)}><Icon name="plus" small />{t("regex.new")}</Button></Panel></div>
	{:else if item.kind === "quick_reply"}<QuickReplyEditor {item} />
	{:else if item.kind === "sticker_pack"}<StickerEditor {item} />
	{:else if item.kind === "status_panel"}<PanelEditor {item} />
	{:else if item.kind === "story_card"}<CardEditor {item} />{/if}
</article>
{#if adding}<RegexDialog script={blank()} onsave={script => void library.save(item, { dataJson: JSON.stringify([...scriptsOf(item), script]) })} onclose={() => (adding = false)} />{/if}

<style>
	article {
		--field: var(--bg-sunken);
		display: flex;
		flex-direction: column;
		gap: var(--space-4);
	}
	header {
		display: flex;
		align-items: center;
		justify-content: space-between;
		gap: var(--space-3);
	}
	h2 {
		overflow: hidden;
		font-size: var(--fs-section-heading);
		font-weight: var(--fw-heavy);
		text-overflow: ellipsis;
	}
	p {
		color: var(--text-secondary);
		font-size: var(--fs-secondary);
	}
	.sheet {
		--field: var(--bg-main);
		padding-top: var(--space-3);
		border-radius: var(--radius-md);
		background: var(--bg-sidebar);
	}
	.lore {
		--bg-main: var(--bg-sunken);
	}
</style>
