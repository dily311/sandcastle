<script lang="ts">
	import type { LibraryItemV1_Serialize as Item } from "$/lib/bindings";
	import { t } from "$/i18n/index.svelte";
	import { lorePattern, splitLoreKeys } from "$/lib/loreKeys";
	import { autosave } from "$/ui/autosave.svelte";
	import Badge from "$/ui/Badge.svelte";
	import Icon from "$/ui/Icon.svelte";
	import IconButton from "$/ui/IconButton.svelte";
	import { createSorting, moved } from "$/ui/sorting.svelte";
	import Switch from "$/ui/Switch.svelte";
	import TextField from "$/ui/TextField.svelte";
	import { useApp } from "../state.svelte";
	import { loreOf, reorderLore, withLore, type Lore } from "./lore";

	/** The entries of one lorebook that hold `words`. */
	let { book, words = "", filter = "all", hideHead = false }: { book: Item; words?: string; filter?: "all" | "on" | "off" | "constant"; hideHead?: boolean } = $props();
	const { library } = useApp();
	const keyHelpId = $props.id();
	const lore = $derived(loreOf(book));
	const canSort = $derived(!words && filter === "all");
	const baseRows = $derived(
		lore
			.map((lore, index) => ({ lore, index }))
			.filter(({ lore }) => {
				if (filter === "on" && !lore.enabled) return false;
				if (filter === "off" && lore.enabled) return false;
				if (filter === "constant" && !lore.constant) return false;
				return [lore.name, lore.content, ...lore.keys].join("\n").toLocaleLowerCase().includes(words);
			}),
	);
	type Row = { lore: Lore; index: number };
	/** Live visual order while dragging an entry. */
	let moving = $state.raw<Row[] | null>(null);
	const rows = $derived(moving ?? baseRows);
	const title = (entry: Lore) => entry.name || entry.keys[0] || t("lore.unnamed");
	let editing = $state<number | null>(null);
	let name = $state("");
	let keys = $state("");
	const keywords = $derived(splitLoreKeys(keys));
	const invalid = $derived(keywords.find(key => lorePattern(key) === null));
	let content = $state("");
	let constant = $state(false);
	let lastSaved = "";
	const draftTitle = $derived(name.trim() || keywords[0] || t("lore.new"));

	const serializeDraft = (index: number, next: Lore) => JSON.stringify({ index, ...next });
	const currentDraft = (): Lore => ({
		name: name.trim(),
		keys: keywords,
		content,
		constant,
		enabled: editing !== null ? (lore[editing]?.enabled ?? true) : true,
	});
	const draftKey = $derived(editing === null ? "" : serializeDraft(editing, currentDraft()));

	const put = (index: number, next: Lore | null) => library.save(book, { dataJson: withLore(book, index, next) });

	function flush() {
		if (editing === null) return;
		const draft = currentDraft();
		if (!draft.content.trim()) return;
		const key = serializeDraft(editing, draft);
		if (key === lastSaved) return;
		lastSaved = key;
		void put(editing, draft);
	}
	autosave(() => draftKey, flush);

	function edit(index: number) {
		flush();
		const known = lore[index];
		name = known?.name ?? "";
		keys = known?.keys.join(", ") ?? "";
		content = known?.content ?? "";
		constant = known?.constant ?? false;
		editing = index;
		lastSaved = known ? serializeDraft(index, known) : "";
	}

	function collapse() {
		flush();
		editing = null;
		lastSaved = "";
	}

	function remove(index: number) {
		if (index >= lore.length) {
			editing = null;
			lastSaved = "";
			return;
		}
		if (editing === index) {
			editing = null;
			lastSaved = "";
		} else if (editing !== null && editing > index) {
			flush();
			editing -= 1;
			lastSaved = serializeDraft(editing, currentDraft());
		}
		void put(index, null);
	}

	export function add() {
		edit(lore.length);
	}

	const sorting = createSorting(
		(from, to) => {
			if (!canSort) return;
			if (editing !== null) collapse();
			moving = moved(rows, from, to);
		},
		async () => {
			if (!moving) return;
			const order = moving.map(r => r.index);
			moving = null;
			await library.save(book, { dataJson: reorderLore(book, order) });
		},
	);
</script>

<section aria-label={book.name}>
	{#if !hideHead}
		<div class="book-head"><h2>{book.name}</h2><small class="count">{lore.length}</small><IconButton icon="plus" label={t("lore.add", { name: book.name })} onclick={add} /></div>
	{/if}
	{#if rows.length || editing === lore.length}
		<div class="entries" {@attach sorting.list}>
			{#each rows as row, i (row.index)}
				{@const open = editing === row.index}
				{@const shownConstant = open ? constant : row.lore.constant}
				{@const shownTitle = open ? (name.trim() || keywords[0] || t("lore.unnamed")) : title(row.lore)}
				<article class:off={!row.lore.enabled} class:open class:held={sorting.held === i}>
					<div class="head">
						{#if canSort}
							<button type="button" class="grip" data-grip aria-label={t("side.reorder", { name: title(row.lore) })} {...sorting.grip(i)}><Icon name="grip" small /></button>
						{/if}
						<Switch label={t("side.use", { name: title(row.lore) })} checked={row.lore.enabled} onchange={enabled => {
							if (open) flush();
							void put(row.index, { ...(open ? currentDraft() : row.lore), enabled });
						}} />
						<button type="button" class="toggle" aria-expanded={open} onclick={() => (open ? collapse() : edit(row.index))}>
							<span class="chev" aria-hidden="true"><Icon name={open ? "down" : "forward"} small /></span>
							<span class="meta">
								<b>{shownTitle}</b>
								{#if !open && !row.lore.constant}<small>{row.lore.keys.join(" · ") || t("lore.noKeys")}</small>{/if}
							</span>
						</button>
						{#if shownConstant}<Badge tone="accent">{t("lore.always")}</Badge>{/if}
						<IconButton icon="trash" label={t("stories.deleteConfirm")} onclick={() => remove(row.index)} />
					</div>
					{#if open}{@render editor()}{/if}
				</article>
			{/each}
			{#if editing === lore.length}
				<article class="open">
					<div class="head">
						<button type="button" class="toggle" aria-expanded="true" onclick={collapse}>
							<span class="chev" aria-hidden="true"><Icon name="down" small /></span>
							<span class="meta"><b>{draftTitle}</b></span>
						</button>
						{#if constant}<Badge tone="accent">{t("lore.always")}</Badge>{/if}
						<IconButton icon="trash" label={t("stories.deleteConfirm")} onclick={() => remove(lore.length)} />
					</div>
					{@render editor()}
				</article>
			{/if}
		</div>
	{:else}
		<p class="note">{t(lore.length ? "common.noMatch" : "lore.empty")}</p>
	{/if}
</section>

{#snippet editor()}
	<div class="body" onfocusout={e => { if (!e.currentTarget.contains(e.relatedTarget as Node | null)) flush(); }}>
		<TextField label={t("lore.name")} bind:value={name} />
		<div>
			<TextField label={t("lore.keys")} placeholder={t("lore.keysPlaceholder")} aria-describedby={keyHelpId} bind:value={keys} />
			<small id={keyHelpId} class="note">{t("lore.keysHelp")}</small>
			{#if invalid}<small role="status">{t("lore.checkPattern", { key: invalid })}</small>{/if}
		</div>
		<TextField label={t("lore.content")} rows={6} bind:value={content} />
		<div class="always"><span aria-hidden="true">{t("lore.constant")}</span><Switch label={t("lore.constant")} checked={constant} onchange={value => { constant = value; flush(); }} /></div>
	</div>
{/snippet}

<style>
	section {
		display: flex;
		flex-direction: column;
		gap: var(--space-8);
	}
	.book-head {
		display: flex;
		align-items: center;
		gap: var(--space-6);
	}
	.book-head > :global(:last-child) {
		margin-left: auto;
	}
	h2 {
		font: var(--text-body-strong);
	}
	.count {
		display: inline;
		margin: 0;
		color: var(--color-text-faint);
		font: var(--text-caption);
		font-variant-numeric: tabular-nums;
	}
	.note {
		color: var(--color-text-soft);
		font: var(--text-caption);
	}
	.entries {
		display: flex;
		flex-direction: column;
		border: var(--stroke-thin) solid var(--color-line);
		border-radius: var(--radius-card);
		background-color: var(--color-card);
		overflow: hidden;
	}
	article {
		padding: var(--space-4) var(--space-12);
		--color-input: var(--color-input-card);
		font: var(--text-body);
	}
	article + article {
		border-top: var(--stroke-thin) solid var(--color-line);
	}
	article.open {
		background-color: var(--color-sunken);
	}
	article.held {
		background-image: linear-gradient(var(--color-hover) 0 0);
	}
	.off .toggle {
		opacity: var(--opacity-off);
	}
	.head {
		display: flex;
		align-items: center;
		gap: var(--space-6);
	}
	.grip {
		display: grid;
		place-items: center;
		flex: none;
		width: var(--space-24);
		height: var(--space-24);
		margin-left: calc(-1 * var(--space-4));
		padding: 0;
		border: 0;
		background: transparent;
		color: var(--color-text-faint);
		cursor: grab;
		touch-action: none;
	}
	.grip:hover,
	.grip:focus-visible {
		color: var(--color-text);
	}
	.toggle {
		flex: 1;
		min-width: 0;
		display: flex;
		align-items: center;
		gap: var(--space-6);
		padding: var(--space-8) var(--space-4);
		border: 0;
		background: none;
		color: inherit;
		font: inherit;
		text-align: start;
		cursor: pointer;
	}
	.chev {
		display: inline-flex;
		flex: none;
		color: var(--color-text-faint);
	}
	.meta {
		display: flex;
		flex: 1;
		flex-direction: column;
		min-width: 0;
		gap: var(--space-2);
	}
	.toggle small {
		margin: 0;
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
	}
	b {
		min-width: 0;
		overflow: hidden;
		font: var(--text-body-medium);
		text-overflow: ellipsis;
		white-space: nowrap;
	}
	small {
		display: block;
		margin-top: var(--space-4);
		color: var(--color-text-soft);
		font: var(--text-caption);
	}
	.body {
		margin-top: var(--space-6);
		padding: var(--space-12) var(--space-4) var(--space-8);
		border-top: var(--stroke-thin) solid var(--color-line);
		display: flex;
		flex-direction: column;
		gap: var(--space-12);
	}
	.always {
		display: flex;
		align-items: center;
		justify-content: space-between;
		gap: var(--space-8);
		font: var(--text-body);
	}
</style>
