<script lang="ts">
	import type { LibraryItemV1_Serialize as Item } from "$/lib/bindings";
	import { useApp } from "$/app/state.svelte";
	import Back from "$/app/Back.svelte";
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
	import DocumentEditor from "./DocumentEditor.svelte";
	import ScriptEditor from "./ScriptEditor.svelte";
	import CardEditor from "./CardEditor.svelte";
	import PanelEditor from "./PanelEditor.svelte";
	import QuickReplyEditor from "./QuickReplyEditor.svelte";
	import StickerEditor from "./StickerEditor.svelte";

	/** `bare` when it stands beside its list. */
	let { item, items, bare = false }: { item: Item; items: MenuItem[]; bare?: boolean } = $props();
	const { library } = useApp();
	let query = $state("");
	let adding = $state(false);
</script>

<article>
	<header>{#if !bare}<Back />{/if}<h2>{item.name}</h2><Menu icon="dots" label={t("stories.menu", { title: item.name })} {items} /></header>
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
	{:else if item.kind === "document"}<DocumentEditor {item} />
	{:else if item.kind === "user_script"}<ScriptEditor {item} />
	{:else if item.kind === "story_card"}<CardEditor {item} />{/if}
</article>
{#if adding}<RegexDialog script={blank()} onsave={script => void library.save(item, { dataJson: JSON.stringify([...scriptsOf(item), script]) })} onclose={() => (adding = false)} />{/if}

<style>
	header > :global(button:first-child) {
		margin-left: calc(-1 * var(--bleed-icon));
	}
	article {
		display: flex;
		flex-direction: column;
		gap: var(--space-16);
	}
	header {
		display: flex;
		align-items: center;
		gap: var(--space-4);
		min-height: var(--height-bar);
	}
	h2 {
		flex: 1;
		min-width: 0;
		overflow: hidden;
		font: var(--text-body-strong);
		text-overflow: ellipsis;
	}
	p {
		color: var(--color-text-soft);
		font: var(--text-body);
	}
	.sheet {
		padding-top: var(--space-12);
		border-radius: var(--radius-card);
		background: var(--color-panel);
	}
</style>
