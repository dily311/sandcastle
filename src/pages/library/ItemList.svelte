<script lang="ts">
	import { drop } from "$/app/drop";
	import type { Snippet } from "svelte";
	import { untrack } from "svelte";
	import { SvelteSet } from "svelte/reactivity";
	import type { LibraryItemV1_Serialize as Item, LibraryKindV1 as Kind } from "$/lib/bindings";
	import { saveFile } from "$/app/files";
	import { byName } from "$/app/listing.svelte";
	import { createShape } from "$/app/shape.svelte";
	import { parse } from "$/app/people";
	import { useApp } from "$/app/state.svelte";
	import { freshBlock, FIRST_WORDS } from "$/app/side/presets";
	import { scriptsOf } from "$/app/side/regexes";
	import { t, language } from "$/i18n/index.svelte";
	import Badge from "$/ui/Badge.svelte";
	import Button from "$/ui/Button.svelte";
	import Dialog from "$/ui/Dialog.svelte";
	import EmptyState from "$/ui/EmptyState.svelte";
	import Icon from "$/ui/Icon.svelte";
	import type { IconName } from "$/ui/icons";
	import IconButton from "$/ui/IconButton.svelte";
	import ListTools from "$/ui/ListTools.svelte";
	import Menu, { type MenuItem } from "$/ui/Menu.svelte";
	import NameDialog from "$/ui/NameDialog.svelte";
	import PickBar from "$/ui/PickBar.svelte";
	import { showError } from "$/ui/notices.svelte";
	import Switch from "$/ui/Switch.svelte";
	import { ago } from "$/ui/time";
	import { bringWritings, documentOf, fileOf, scriptOf, writingFiles } from "./writings";
	import ItemPage from "./ItemPage.svelte";

	/** The items of one kind, and the one that is open: in place of the list, or beside it when `split`. */
	let { kind, id, onopen, onleave, title, head, split = false }: { kind: Kind; id: string | undefined; onopen: (item: Item) => void; onleave: () => void; title?: Snippet; /** What stands over the list and its tools. */ head?: Snippet; split?: boolean } = $props();
	const app = useApp();
	const { library } = app;
	const lore = $derived(kind === "lorebook");
	/** These are only names, so cards would say nothing more. */
	const plainly = $derived(lore || kind === "preset");
	const icons: Record<Kind, IconName> = { preset: "manage", lorebook: "world", regex: "regex", quick_reply: "bolt", sticker_pack: "smile", font: "edit", status_panel: "status", story_card: "card", theme: "theme", document: "overview", user_script: "code", agent_chat: "ask" };
	const item = $derived(library.get(id));
	let query = $state("");
	const words = $derived(query.trim().toLocaleLowerCase());
	const all = $derived(library.all(kind).toSorted((a, b) => byName(a.name, b.name)));
	const shown = $derived(all.filter(i => i.name.toLocaleLowerCase().includes(words) || ((lore || kind === "document") && i.dataJson.toLocaleLowerCase().includes(words))));
	let renaming = $state.raw<Item | null>(null);
	let removing = $state.raw<Item | null>(null);

	$effect(() => void library.load().catch(error => showError(t("error.load"), error)));
	/** How much is inside. */
	const sizeOf = (i: Item) => {
		if (i.kind === "regex") return String(scriptsOf(i).length);
		const data = parse(i.dataJson);
		const parts = [data.entries, data.promptOrder, data.stickers, data.variables].find(Array.isArray);
		return parts ? String(parts.length) : "";
	};
	const whose = (i: Item) => (i.scope === "global" ? t("side.global") : i.scope === "character" ? app.person(i.scopeId)?.name : app.story(i.scopeId ?? "")?.title) ?? t("library.gone");
	const uses = (i: Item) => (i.kind === "preset" || (i.scope === "global" && i.kind !== "document" && i.kind !== "user_script") ? [] : i.kind === "document" ? [documentOf(i).text.trim().slice(0, 120)].filter(Boolean) : i.kind === "user_script" ? [scriptOf(i).about, i.scope === "global" ? "" : whose(i)].filter(Boolean) : [whose(i)]);
	const shape = createShape(untrack(() => `library.${kind}`), "list");
	const layout = $derived(split || plainly ? "list" : shape.now.layout);
	/** Things marked to be deleted together, while they are being picked. */
	let picked = $state.raw<SvelteSet<string> | null>(null);
	async function removePicked() {
		const gone = [...(picked ?? [])];
		picked = null;
		for (const one of gone) await library.remove(one);
	}
	const press = (i: Item) => (picked ? void (picked.has(i.id) ? picked.delete(i.id) : picked.add(i.id)) : onopen(i));

	const first: Record<Kind, unknown> = {
		preset: { prompts: [{ ...freshBlock(t("preset.main")), identifier: "main", content: FIRST_WORDS }, { ...freshBlock(t("preset.history")), identifier: "chatHistory", marker: true }], promptOrder: ["main", "chatHistory"], temperature: null, maxTokens: null, topP: null, topK: null },
		lorebook: { entries: [] },
		regex: [],
		sticker_pack: { stickers: [] },
		status_panel: { variables: [], template: "" },
		story_card: { tag: "Note", description: "", attributes: [{ name: "title", description: "", default: "" }], template: '<Box tone="paper"><Text bold>{{title}}</Text>{{children}}</Box>' },
		quick_reply: { name: t("library.new.quick_reply"), entries: [{ label: "", message: "", title: "" }], autoSend: false },
		font: { faces: [] },
		theme: { light: {}, dark: {} },
		document: { text: "" },
		user_script: { code: "", about: "" },
		agent_chat: { talks: [] },
	};
	const plain = (k: Kind) => (k === "font" || k === "theme" || k === "agent_chat" ? "preset" : k);
	async function create() {
		const made = await library.add(kind, t(`library.new.${plain(kind)}`), first[kind]);
		if (made) onopen(made);
	}
	async function bring(given?: File[]) {
		const [made] = kind === "document" || kind === "user_script" ? await bringWritings(library, kind, given) : await library.importFile(kind, "global", null, given);
		if (made) onopen(made);
	}
	async function send(i: Item) {
		try {
			if (i.kind === "document" || i.kind === "user_script") return await saveFile(...fileOf(i.kind, i));
			if (i.kind === "lorebook") {
				const file = await app.commands.tavernExportLorebookV1(i.id);
				return await saveFile(file.fileName, new Blob([Uint8Array.from(atob(file.payloadBase64), c => c.charCodeAt(0))], { type: file.mimeType }));
			}
			await saveFile(`${i.name.replace(/[\\/:*?"<>|]/g, "_")}.json`, new Blob([JSON.stringify(JSON.parse(i.dataJson), null, 2)], { type: "application/json" }));
		} catch (error) {
			showError(t("error.export"), error);
		}
	}
	const menu = (i: Item): MenuItem[] => [
		{ label: t("stories.rename"), icon: "edit", run: () => (renaming = i) },
		{ label: t("library.copy"), icon: "copy", run: () => void library.add(i.kind, t("stories.copyOf", { title: i.name }), JSON.parse(i.dataJson), i.scope, i.scopeId) },
		...(i.kind === "sticker_pack" ? [] : [{ label: t("menu.export"), icon: "download" as const, run: () => void send(i) }]),
		{ label: t("stories.delete"), icon: "trash", danger: true, separated: true, run: () => (removing = i) },
	];
	async function remove() {
		const gone = removing!;
		removing = null;
		await library.remove(gone.id);
		if (id === gone.id) onleave();
	}
</script>

{#snippet picking()}
	{@const marks = picked!}
	<PickBar count={marks.size} all={marks.size === shown.length} body={t(app.settings?.deletePermanently ? "library.deletePermanentBody" : "library.deleteBody")} onall={() => (marks.size === shown.length ? marks.clear() : shown.forEach(i => marks.add(i.id)))} ondelete={removePicked} onclose={() => (picked = null)} />
{/snippet}
{#snippet everything()}
	<div class="page" {@attach kind !== "sticker_pack" && drop(kind === "document" || kind === "user_script" ? writingFiles[kind] : ".json", bring, { over: "[data-region=main]", one: kind !== "document" && kind !== "user_script" })}>
		{#if title}<div class="title">{@render title()}</div>{/if}
		{@render head?.()}
		<ListTools search={t("common.search")} bind:query shape={split || plainly ? undefined : shape} onpick={shown.length ? () => (picked = new SvelteSet()) : undefined} picking={picked ? picking : undefined}>
			{#snippet end()}
				{#if kind === "sticker_pack"}<IconButton icon="plus" label={t("library.create")} onclick={create} />
				{:else}<Menu icon="plus" label={t("library.add")} items={[{ label: t("library.create"), icon: "plus", run: create }, { label: t("side.fromFile"), icon: "download", run: () => bring() }]} />{/if}
			{/snippet}
		</ListTools>
		{#if shown.length}
			<ul class={lore ? "book-list" : layout} class:sc-rows={!lore && layout === "list"} style:--width-tile={shape.tile} aria-label={t(`library.${plain(kind)}`)}>
				{#each shown as i (i.id)}
					{#if lore}
						{@const count = sizeOf(i)}
						{@const selected = Boolean(picked?.has(i.id))}
						<li class="book-row" class:off={!i.enabled} class:picked={selected} class:current={split && i.id === id}>
							{#if picked}
								<span class="book-check" class:checked={selected} aria-hidden="true">{selected ? "✓" : ""}</span>
							{:else}
								<span class="book-icon" aria-hidden="true"><Icon name="world" /></span>
							{/if}
							<button type="button" class="book-main" aria-pressed={picked ? selected : undefined} aria-current={split && i.id === id ? "page" : undefined} onclick={() => press(i)}>
								<b class="book-title">{i.name}</b>
								<span class="book-badges"><Badge>{whose(i)}</Badge></span>
							</button>
							<span class="book-meta">{count ? `${count} · ` : ""}{ago(Number(i.updatedAtMs), language())}</span>
							{#if !picked}
								<span class="ends">
									<Switch label={t("side.use", { name: i.name })} checked={i.enabled} onchange={enabled => library.save(i, { enabled })} />
									<Menu label={t("stories.menu", { title: i.name })} items={menu(i)} />
									<span class="book-chev" aria-hidden="true"><Icon name="forward" small /></span>
								</span>
							{/if}
						</li>
					{:else}
						<li class:off={!i.enabled} class:picked={picked?.has(i.id)} class:current={split && i.id === id}>
							<button type="button" aria-pressed={picked ? picked.has(i.id) : undefined} aria-current={split && i.id === id ? "page" : undefined} onclick={() => press(i)}><b>{i.name}</b>{#if (split || shape.now.words) && uses(i).length}<small>{uses(i).join(" · ")}</small>{/if}</button>
							<small class="size">{sizeOf(i)}</small>
							{#if !picked}<span class="ends">{#if kind !== "preset" && kind !== "document"}<Switch label={t("side.use", { name: i.name })} checked={i.enabled} onchange={enabled => library.save(i, { enabled })} />{/if}
							<Menu label={t("stories.menu", { title: i.name })} items={menu(i)} /></span>{/if}
						</li>
					{/if}
				{/each}
			</ul>
		{:else}
			<EmptyState icon={all.length ? "search" : icons[kind]} title={t(all.length ? "common.noMatch" : "library.empty")} body={all.length ? undefined : t(kind === "sticker_pack" ? "library.emptyPack" : "library.emptyBody")} />
		{/if}
	</div>
{/snippet}
{#snippet one(item: Item)}{#key item.id}<ItemPage {item} items={menu(item)} bare={split} />{/key}{/snippet}

{#if split}
	<div class="split">
		{@render everything()}
		<div class="beside">{#if item}{@render one(item)}{:else}<EmptyState title={t("library.pickOne")} />{/if}</div>
	</div>
{:else if item}{@render one(item)}
{:else}{@render everything()}{/if}

{#if renaming}
	{@const target = renaming}
	<NameDialog title={t("stories.rename")} label={t("providers.name")} value={target.name} onsave={name => (void library.save(target, { name }), (renaming = null))} onclose={() => (renaming = null)} />
{/if}
{#if removing}
	<Dialog title={t("people.deleteTitle", { name: removing.name })} onclose={() => (removing = null)}>
		<p class="about">{t(app.settings?.deletePermanently ? "library.deletePermanentBody" : "library.deleteBody")}</p>
		<div class="confirm"><Button onclick={() => (removing = null)}>{t("common.cancel")}</Button><Button look="danger" onclick={remove}>{t("stories.deleteConfirm")}</Button></div>
	</Dialog>
{/if}

<style>
	.page {
		display: flex;
		flex-direction: column;
		gap: var(--space-4);
		min-width: 0;
	}
	.title {
		display: flex;
		align-items: center;
		min-height: calc(var(--height-control) + var(--space-4));
		padding-top: var(--space-4);
	}
	.title > :global(button:first-child) {
		margin-left: calc(-1 * var(--bleed-icon));
	}
	.split {
		display: grid;
		grid-template-columns: var(--width-list) minmax(0, 1fr);
		gap: var(--space-24);
		align-items: start;
	}
	.split > .page {
		position: sticky;
		top: 0;
	}
	.beside {
		padding-top: var(--space-4);
	}
	.size {
		flex: none;
		font-variant-numeric: tabular-nums;
	}
	.list .size {
		width: var(--width-number);
	}
	.cards .size {
		padding: 0 var(--space-16);
	}
	.current {
		background-color: var(--color-selected);
	}
	.about {
		color: var(--color-text-soft);
		font: var(--text-body);
	}
	.ends {
		display: flex;
		align-items: center;
		gap: var(--space-8);
	}
	.cards {
		display: grid;
		grid-template-columns: repeat(auto-fill, minmax(min(100%, var(--width-tile)), 1fr));
		gap: var(--space-12);
	}
	.cards li {
		border-radius: var(--radius-card);
		background-color: var(--color-tile, var(--color-card));
		flex-direction: column;
		align-items: stretch;
		min-height: 7rem;
		padding: 0 0 var(--space-6);
	}
	.cards .ends {
		justify-content: flex-end;
		padding-right: var(--space-8);
	}
	.cards small {
		display: -webkit-box;
		overflow: hidden;
		-webkit-box-orient: vertical;
		-webkit-line-clamp: 3;
		line-clamp: 3;
	}
	.list small {
		overflow: hidden;
		max-width: 100%;
		text-overflow: ellipsis;
		white-space: nowrap;
	}
	.picked {
		outline: var(--stroke-thick) solid var(--color-text);
	}
	ul {
		display: flex;
		flex-direction: column;
		margin: 0;
		padding: 0;
		list-style: none;
	}
	li {
		display: flex;
		align-items: center;
		gap: var(--space-8);
		padding-right: var(--space-8);
		--color-input: var(--color-input-card);
	}
	.off b {
		opacity: var(--opacity-off);
	}
	li > button {
		display: flex;
		flex: 1;
		flex-direction: column;
		min-width: 0;
		padding: var(--space-6) 0;
		border: 0;
		background: transparent;
		text-align: left;
	}
	li {
		position: relative;
	}
	/* The whole line opens it, under the switch and the menu. */
	li > button::before {
		position: absolute;
		inset: 0;
		content: "";
	}
	li > button:focus-visible {
		outline: 0;
	}
	li:has(> button:focus-visible) {
		outline: var(--stroke-focus) solid var(--color-focus);
		outline-offset: calc(-1 * var(--stroke-focus));
	}
	li:hover {
		background-image: linear-gradient(var(--color-hover) 0 0);
	}
	.cards li > button {
		padding: var(--space-12) var(--space-16);
	}
	b {
		font: var(--text-body-medium);
	}
	.ends {
		position: relative;
		z-index: var(--layer-content);
	}
	small {
		color: var(--color-text-soft);
		font: var(--text-caption);
	}
	.confirm {
		display: flex;
		justify-content: flex-end;
		gap: var(--space-8);
	}
	/* v1-style WorldInfo book list */
	.book-list {
		border: var(--stroke-thin) solid var(--color-line);
		border-radius: var(--radius-card);
		background-color: var(--color-card);
		overflow: hidden;
	}
	.book-row {
		gap: var(--space-12);
		padding: var(--space-12) var(--space-16);
	}
	.book-row + .book-row {
		border-top: var(--stroke-thin) solid var(--color-line);
	}
	.book-icon {
		display: grid;
		place-items: center;
		width: var(--size-avatar-item);
		height: var(--size-avatar-item);
		flex: none;
		border-radius: var(--radius-control);
		background-color: var(--color-sunken);
		color: var(--color-text-soft);
	}
	.book-check {
		display: grid;
		place-items: center;
		width: var(--space-20);
		height: var(--space-20);
		flex: none;
		border: var(--stroke-thick) solid var(--color-line-strong);
		border-radius: var(--radius-small);
		background-color: var(--color-card);
		color: var(--color-on-accent);
		font: var(--text-caption-strong);
	}
	.book-check.checked {
		border-color: var(--color-accent);
		background-color: var(--color-accent);
	}
	.book-main {
		gap: var(--space-4);
		padding: 0;
	}
	.book-title {
		font: var(--text-body-strong);
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
	}
	.book-badges {
		display: flex;
		flex-wrap: wrap;
		gap: var(--space-4);
	}
	.book-meta {
		flex: none;
		color: var(--color-text-faint);
		font: var(--text-caption);
		font-variant-numeric: tabular-nums;
		white-space: nowrap;
	}
	.book-chev {
		display: inline-flex;
		color: var(--color-text-faint);
	}
</style>
