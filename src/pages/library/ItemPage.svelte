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
	import IconButton from "$/ui/IconButton.svelte";
	import Menu, { type MenuItem } from "$/ui/Menu.svelte";
	import SearchField from "$/ui/SearchField.svelte";
	import { loreOf } from "$/app/side/lore";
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
	let bookName = $state("");
	let loreFilter = $state<"all" | "on" | "off" | "constant">("all");
	let loreBook = $state<ReturnType<typeof LoreBook>>();
	const loreCount = $derived(item.kind === "lorebook" ? loreOf(item).length : 0);
	const filterChoices = [
		["all", "stories.filter.all"],
		["on", "lore.filterOn"],
		["off", "lore.filterOff"],
		["constant", "lore.always"],
	] as const;
	const filterItems = $derived<MenuItem[]>(
		filterChoices.map(([value, key]) => ({
			label: t(key),
			checked: loreFilter === value,
			run: () => (loreFilter = value),
		})),
	);
	const activeFilterLabel = $derived(
		loreFilter === "all" ? "" : t(filterChoices.find(([value]) => value === loreFilter)?.[1] ?? "stories.filter.all"),
	);
	$effect(() => { bookName = item.name; });
	function saveBookName() {
		const trimmed = bookName.trim();
		if (trimmed && trimmed !== item.name) void library.save(item, { name: trimmed });
		else bookName = item.name;
	}
</script>

<article>
	<header>
		{#if !bare}<Back />{/if}
		{#if item.kind === "lorebook"}
			<h2 class="book-title" aria-label={item.name}>
				<input
					class="book-name"
					aria-label={t("providers.name")}
					bind:value={bookName}
					onblur={saveBookName}
					onkeydown={e => e.key === "Enter" && e.currentTarget.blur()}
				/>
			</h2>
			<small class="count">{loreCount}</small>
		{:else}
			<h2>{item.name}</h2>
		{/if}
		<Menu icon="dots" label={t("stories.menu", { title: item.name })} {items} />
	</header>
	{#if item.kind === "preset"}
		<p>{t("side.presetShared")}</p>
		<div class="sheet"><Panel><PresetEditor preset={item} /></Panel></div>
	{:else if item.kind === "lorebook"}
		<div class="lore-tools">
			<SearchField label={t("lore.search")} bind:value={query} />
			<span class="filter-wrap" class:changed={loreFilter !== "all"}>
				<Menu icon="filter" label={t("stories.filter")} items={filterItems} />
			</span>
			{#if activeFilterLabel}
				<button type="button" class="sc-press active-filter" onclick={() => (loreFilter = "all")}>
					<span>{activeFilterLabel}</span><Icon name="close" small />
				</button>
			{/if}
			<IconButton icon="plus" label={t("lore.add", { name: item.name })} onclick={() => loreBook?.add()} />
		</div>
		<div class="lore"><LoreBook bind:this={loreBook} book={item} words={query.trim().toLocaleLowerCase()} filter={loreFilter} hideHead /></div>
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
	.book-title {
		overflow: visible;
	}
	.book-name {
		width: 100%;
		min-width: 0;
		padding: var(--space-4) var(--space-6);
		margin-left: calc(-1 * var(--space-6));
		border: var(--stroke-thin) solid transparent;
		border-radius: var(--radius-control);
		background: transparent;
		color: var(--color-text);
		font: var(--text-body-strong);
	}
	.book-name:hover {
		border-color: var(--color-line);
	}
	.book-name:focus {
		outline: none;
		border-color: var(--color-accent);
		background-color: var(--color-card);
	}
	.count {
		flex: none;
		color: var(--color-text-faint);
		font: var(--text-caption);
		font-variant-numeric: tabular-nums;
	}
	.lore-tools {
		display: flex;
		flex-wrap: wrap;
		align-items: center;
		gap: var(--space-6);
	}
	.lore-tools > :global(label) {
		flex: 1;
		min-width: 0;
	}
	.filter-wrap {
		position: relative;
		display: inline-flex;
		flex: none;
	}
	.changed::after {
		position: absolute;
		top: var(--space-4);
		right: var(--space-4);
		width: var(--space-6);
		height: var(--space-6);
		border-radius: var(--radius-round);
		background-color: var(--color-text);
		content: "";
		pointer-events: none;
	}
	.active-filter {
		display: inline-flex;
		align-items: center;
		gap: var(--space-4);
		min-height: var(--height-control-small);
		padding: 0 var(--space-8);
		border-radius: var(--radius-control);
		background-color: var(--color-selected);
		color: var(--color-on-selected);
		font: var(--text-caption-medium);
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
