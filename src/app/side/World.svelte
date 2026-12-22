<script lang="ts">
	import type { LibraryItemV1_Serialize as Item, StoryRecordV1_Serialize as Story } from "$/lib/bindings";
	import { t } from "$/i18n/index.svelte";
	import Button from "$/ui/Button.svelte";
	import Dialog from "$/ui/Dialog.svelte";
	import EmptyState from "$/ui/EmptyState.svelte";
	import Icon from "$/ui/Icon.svelte";
	import IconButton from "$/ui/IconButton.svelte";
	import Switch from "$/ui/Switch.svelte";
	import TextField from "$/ui/TextField.svelte";
	import { useApp } from "../state.svelte";
	import Filters from "./Filters.svelte";
	import { loreOf, withLore, type Lore } from "./lore";
	import Panel from "./Panel.svelte";

	let { story }: { story: Story } = $props();
	const app = useApp();
	const { library } = app;
	let query = $state("");
	let only = $state("");
	let editing = $state.raw<{ book: Item; index: number } | null>(null);
	let name = $state("");
	let keys = $state("");
	let content = $state("");
	let constant = $state(false);

	/** The books this story reads from: its own and those of its characters. */
	const books = $derived([...(library.binding(story.id)?.lorebookIds ?? []).flatMap(id => library.get(id) ?? []), ...app.castOf(story.id).flatMap(id => library.of("lorebook", "character", id))].filter((book, i, all) => book.enabled && all.indexOf(book) === i));
	const shelf = $derived(books.map(book => ({ book, lore: loreOf(book) })));
	const words = $derived(query.trim().toLocaleLowerCase());
	const found = $derived(shelf.filter(s => !only || s.book.id === only).map(s => ({ ...s, rows: s.lore.map((lore, index) => ({ lore, index })).filter(({ lore }) => [lore.name, lore.content, ...lore.keys].join("\n").toLocaleLowerCase().includes(words)) })));
	const on = $derived(shelf.flatMap(s => s.lore).filter(l => l.enabled));
	const title = (lore: Lore) => lore.name || lore.keys[0] || t("lore.unnamed");

	const put = (book: Item, index: number, lore: Lore | null) => library.save(book, { dataJson: withLore(book, index, lore) });
	function edit(book: Item, index: number, lore?: Lore) {
		name = lore?.name ?? "";
		keys = lore?.keys.join(", ") ?? "";
		content = lore?.content ?? "";
		constant = lore?.constant ?? false;
		editing = { book, index };
	}
	function submit(e: SubmitEvent) {
		e.preventDefault();
		if (!editing || !content.trim()) return;
		const { book, index } = editing;
		editing = null;
		const split = keys.split(",").map(k => k.trim()).filter(Boolean);
		void put(book, index, { name: name.trim(), keys: split, content, constant, enabled: loreOf(book)[index]?.enabled ?? true });
	}
	async function start() {
		const made = await library.add("lorebook", t("lore.bookOf", { title: story.title }), { entries: [] });
		if (!made) return;
		await library.bind(story.id, { lorebookIds: [...(library.binding(story.id)?.lorebookIds ?? []), made.id] });
		edit(made, 0);
	}
</script>

<Panel>
	{#if books.length}
		<TextField label={t("lore.search")} bare type="search" placeholder={t("lore.search")} bind:value={query} />
		{#if books.length > 1}<Filters label={t("lore.book")} value={only} options={[{ value: "", label: t("times.all") }, ...books.map(b => ({ value: b.id, label: b.name }))]} onchange={value => (only = value)} />{/if}
		<p class="note">{t("lore.count", { count: String(on.length), always: String(on.filter(l => l.constant).length) })}</p>
		{#each found as { book, lore, rows } (book.id)}
			<section aria-label={book.name}>
				<h2>{book.name}<IconButton icon="plus" label={t("lore.add", { name: book.name })} onclick={() => edit(book, lore.length)} /></h2>
				{#each rows as row (row.index)}
					<article class:off={!row.lore.enabled}>
						<div class="head"><b>{title(row.lore)}</b><IconButton icon="edit" label={t("side.edit", { name: title(row.lore) })} onclick={() => edit(book, row.index, row.lore)} /><Switch label={t("side.use", { name: title(row.lore) })} checked={row.lore.enabled} onchange={enabled => put(book, row.index, { ...row.lore, enabled })} /></div>
						<p>{row.lore.content}</p>
						<small>{row.lore.constant ? t("lore.always") : row.lore.keys.join(", ") || t("lore.noKeys")}</small>
					</article>
				{:else}
					<p class="note">{t(lore.length ? "common.noMatch" : "lore.empty")}</p>
				{/each}
			</section>
		{/each}
		<p class="note">{t("lore.shared")}</p>
	{:else}
		<EmptyState title={t("lore.none")} body={t("lore.noneHelp")}><Button onclick={start}><Icon name="plus" small />{t("lore.first")}</Button></EmptyState>
	{/if}
</Panel>

{#if editing}
	{@const { book, index } = editing}
	<Dialog title={t(index < loreOf(book).length ? "lore.edit" : "lore.new")} onclose={() => (editing = null)}>
		<form onsubmit={submit}>
			<TextField label={t("lore.name")} bind:value={name} />
			<TextField label={t("lore.keys")} placeholder={t("lore.keysPlaceholder")} bind:value={keys} />
			<TextField label={t("lore.content")} rows={6} bind:value={content} />
			<div class="always"><span aria-hidden="true">{t("lore.constant")}</span><Switch label={t("lore.constant")} checked={constant} onchange={value => (constant = value)} /></div>
			<div class="actions">
				<Button look="primary" type="submit" disabled={!content.trim()}>{t("common.save")}</Button>
				{#if index < loreOf(book).length}<Button look="danger" onclick={() => (void put(book, index, null), (editing = null))}>{t("stories.deleteConfirm")}</Button>{/if}
			</div>
		</form>
	</Dialog>
{/if}

<style>
	article {
		padding: var(--space-1) var(--space-2) var(--space-2) var(--space-3);
		border-radius: var(--radius-sm);
		background: var(--bg-main);
		font-size: var(--fs-secondary);
	}
	.off > :not(.head),
	.off b {
		opacity: 0.55;
	}
	.head {
		display: flex;
		align-items: center;
		gap: 0.25rem;
	}
	b {
		flex: 1;
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
	}
	article p {
		display: -webkit-box;
		overflow: hidden;
		-webkit-box-orient: vertical;
		-webkit-line-clamp: 4;
		line-clamp: 4;
	}
	small {
		display: block;
		margin-top: 0.25rem;
		color: var(--text-secondary);
		font-size: var(--fs-caption);
	}
	form {
		display: flex;
		flex-direction: column;
		gap: var(--space-3);
	}
	.always,
	.actions {
		display: flex;
		align-items: center;
		justify-content: space-between;
		gap: var(--space-2);
		font-size: var(--fs-secondary);
	}
</style>
