<script lang="ts">
	import type { StoryRecordV1_Serialize as Story } from "$/lib/bindings";
	import { t } from "$/i18n/index.svelte";
	import Button from "$/ui/Button.svelte";
	import EmptyState from "$/ui/EmptyState.svelte";
	import Icon from "$/ui/Icon.svelte";
	import TextField from "$/ui/TextField.svelte";
	import { useApp } from "../state.svelte";
	import Filters from "./Filters.svelte";
	import { loreOf } from "./lore";
	import LoreBook from "./LoreBook.svelte";
	import Panel from "./Panel.svelte";

	let { story }: { story: Story } = $props();
	const app = useApp();
	const { library } = app;
	let query = $state("");
	let only = $state("");
	let started = $state<string | null>(null);

	/** The books this story reads from: its own and those of its characters. */
	const books = $derived([...(library.binding(story.id)?.lorebookIds ?? []).flatMap(id => library.get(id) ?? []), ...app.castOf(story.id).flatMap(id => library.of("lorebook", "character", id))].filter((book, i, all) => book.enabled && all.indexOf(book) === i));
	const on = $derived(books.flatMap(loreOf).filter(l => l.enabled));

	async function start() {
		const made = await library.add("lorebook", t("lore.bookOf", { title: story.title }), { entries: [] });
		if (!made) return;
		started = made.id;
		await library.bind(story.id, { lorebookIds: [...(library.binding(story.id)?.lorebookIds ?? []), made.id] });
	}
</script>

<Panel>
	{#if books.length}
		<TextField label={t("lore.search")} bare type="search" placeholder={t("lore.search")} bind:value={query} />
		{#if books.length > 1}<Filters label={t("lore.book")} value={only} options={[{ value: "", label: t("times.all") }, ...books.map(b => ({ value: b.id, label: b.name }))]} onchange={value => (only = value)} />{/if}
		<p class="note">{t("lore.count", { count: String(on.length), always: String(on.filter(l => l.constant).length) })}</p>
		{#each books.filter(b => !only || b.id === only) as book (book.id)}<LoreBook {book} words={query.trim().toLocaleLowerCase()} starting={started === book.id} />{/each}
		<p class="note">{t("lore.shared")}</p>
	{:else}
		<EmptyState title={t("lore.none")} body={t("lore.noneHelp")}><Button onclick={start}><Icon name="plus" small />{t("lore.first")}</Button></EmptyState>
	{/if}
</Panel>
