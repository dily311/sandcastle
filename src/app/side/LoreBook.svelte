<script lang="ts">
	import type { LibraryItemV1_Serialize as Item } from "$/lib/bindings";
	import { t } from "$/i18n/index.svelte";
	import { lorePattern, splitLoreKeys } from "$/lib/loreKeys";
	import Button from "$/ui/Button.svelte";
	import Dialog from "$/ui/Dialog.svelte";
	import IconButton from "$/ui/IconButton.svelte";
	import Switch from "$/ui/Switch.svelte";
	import TextField from "$/ui/TextField.svelte";
	import { useApp } from "../state.svelte";
	import { loreOf, withLore, type Lore } from "./lore";

	/** The entries of one lorebook that hold `words`. */
	let { book, words = "" }: { book: Item; words?: string } = $props();
	const { library } = useApp();
	const lore = $derived(loreOf(book));
	const rows = $derived(lore.map((lore, index) => ({ lore, index })).filter(({ lore }) => [lore.name, lore.content, ...lore.keys].join("\n").toLocaleLowerCase().includes(words)));
	const title = (lore: Lore) => lore.name || lore.keys[0] || t("lore.unnamed");
	// svelte-ignore state_referenced_locally
	let editing = $state<number | null>(null);
	let name = $state("");
	let keys = $state("");
	const keywords = $derived(splitLoreKeys(keys));
	const invalid = $derived(keywords.find(key => lorePattern(key) === null));
	let content = $state("");
	let constant = $state(false);

	const put = (index: number, next: Lore | null) => library.save(book, { dataJson: withLore(book, index, next) });
	function edit(index: number) {
		const known = lore[index];
		name = known?.name ?? "";
		keys = known?.keys.join(", ") ?? "";
		content = known?.content ?? "";
		constant = known?.constant ?? false;
		editing = index;
	}
	function submit(e: SubmitEvent) {
		e.preventDefault();
		if (editing === null || !content.trim()) return;
		const index = editing;
		editing = null;
		void put(index, { name: name.trim(), keys: keywords, content, constant, enabled: lore[index]?.enabled ?? true });
	}
</script>

<section aria-label={book.name}>
	<h2>{book.name}<IconButton icon="plus" label={t("lore.add", { name: book.name })} onclick={() => edit(lore.length)} /></h2>
	{#each rows as row (row.index)}
		<article class:off={!row.lore.enabled}>
			<div class="head"><b>{title(row.lore)}</b><IconButton icon="edit" label={t("side.edit", { name: title(row.lore) })} onclick={() => edit(row.index)} /><Switch label={t("side.use", { name: title(row.lore) })} checked={row.lore.enabled} onchange={enabled => put(row.index, { ...row.lore, enabled })} /></div>
			<p>{row.lore.content}</p>
			<small>{row.lore.constant ? t("lore.always") : row.lore.keys.join(", ") || t("lore.noKeys")}</small>
		</article>
	{:else}
		<p class="note">{t(lore.length ? "common.noMatch" : "lore.empty")}</p>
	{/each}
</section>

{#if editing !== null}
	{@const index = editing}
	<Dialog title={t(index < lore.length ? "lore.edit" : "lore.new")} onclose={() => (editing = null)}>
		<form onsubmit={submit}>
			<TextField label={t("lore.name")} bind:value={name} />
			<div>
				<TextField label={t("lore.keys")} placeholder={t("lore.keysPlaceholder")} aria-describedby="lore-key-help" bind:value={keys} />
				<small id="lore-key-help" class="note">{t("lore.keysHelp")}</small>
				{#if invalid}<small role="status">{t("lore.checkPattern", { key: invalid })}</small>{/if}
			</div>
			<TextField label={t("lore.content")} rows={6} bind:value={content} />
			<div class="always"><span aria-hidden="true">{t("lore.constant")}</span><Switch label={t("lore.constant")} checked={constant} onchange={value => (constant = value)} /></div>
			<div class="actions">
				<Button look="primary" type="submit" disabled={!content.trim()}>{t("common.save")}</Button>
				{#if index < lore.length}<Button look="danger" onclick={() => (void put(index, null), (editing = null))}>{t("stories.deleteConfirm")}</Button>{/if}
			</div>
		</form>
	</Dialog>
{/if}

<style>
	section {
		display: flex;
		flex-direction: column;
		gap: var(--space-8);
	}
	h2 {
		display: flex;
		align-items: center;
		justify-content: space-between;
	}
	.note {
		color: var(--color-text-soft);
		font: var(--text-caption);
	}
	article {
		padding: var(--space-4) var(--space-8) var(--space-8) var(--space-12);
		border-radius: var(--radius-control);
		background-color: var(--color-card);
		--color-input: var(--color-input-card);
		font: var(--text-body);
	}
	.off > :not(.head),
	.off b {
		opacity: var(--opacity-off);
	}
	.head {
		display: flex;
		align-items: center;
		gap: var(--space-4);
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
		margin-top: var(--space-4);
		color: var(--color-text-soft);
		font: var(--text-caption);
	}
	form {
		display: flex;
		flex-direction: column;
		gap: var(--space-12);
	}
	.always,
	.actions {
		display: flex;
		align-items: center;
		justify-content: space-between;
		gap: var(--space-8);
		font: var(--text-body);
	}
</style>
