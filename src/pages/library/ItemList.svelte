<script lang="ts">
	import type { Snippet } from "svelte";
	import { SvelteSet } from "svelte/reactivity";
	import type { LibraryItemV1_Serialize as Item, LibraryKindV1 as Kind } from "$/lib/bindings";
	import { saveFile } from "$/app/files";
	import { byName } from "$/app/listing.svelte";
	import { createShape } from "$/app/shape.svelte";
	import { useApp } from "$/app/state.svelte";
	import { freshBlock, FIRST_WORDS } from "$/app/side/presets";
	import { t } from "$/i18n/index.svelte";
	import Button from "$/ui/Button.svelte";
	import Dialog from "$/ui/Dialog.svelte";
	import EmptyState from "$/ui/EmptyState.svelte";
	import Icon from "$/ui/Icon.svelte";
	import Menu, { type MenuItem } from "$/ui/Menu.svelte";
	import NameDialog from "$/ui/NameDialog.svelte";
	import PickBar from "$/ui/PickBar.svelte";
	import { showError } from "$/ui/notices.svelte";
	import Switch from "$/ui/Switch.svelte";
	import SearchField from "$/ui/SearchField.svelte";
	import { bringWritings, documentOf, fileOf, scriptOf } from "./writings";
	import ItemPage from "./ItemPage.svelte";

	/** The items of one kind, and the one that is open. `children` stand between the tools and the list. */
	let { kind, id, onopen, onleave, children }: { kind: Kind; id: string | undefined; onopen: (item: Item) => void; onleave: () => void; children?: Snippet } = $props();
	const app = useApp();
	const { library } = app;
	const lore = $derived(kind === "lorebook");
	const item = $derived(library.get(id));
	let query = $state("");
	const words = $derived(query.trim().toLocaleLowerCase());
	const all = $derived(library.all(kind).toSorted((a, b) => byName(a.name, b.name)));
	const shown = $derived(all.filter(i => i.name.toLocaleLowerCase().includes(words) || ((lore || kind === "document") && i.dataJson.toLocaleLowerCase().includes(words))));
	let renaming = $state.raw<Item | null>(null);
	let removing = $state.raw<Item | null>(null);

	$effect(() => void library.load().catch(error => showError(t("error.load"), error)));
	const whose = (i: Item) => (i.scope === "global" ? t("side.global") : i.scope === "character" ? app.person(i.scopeId)?.name : app.story(i.scopeId ?? "")?.title) ?? t("library.gone");
	const uses = (i: Item) => (i.kind === "preset" ? [] : i.kind === "document" ? [documentOf(i).text.trim().slice(0, 120)].filter(Boolean) : i.kind === "user_script" ? [scriptOf(i).about, whose(i)].filter(Boolean) : [whose(i)]);
	const shape = createShape("library", "list");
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
	async function bring() {
		const [made] = kind === "document" || kind === "user_script" ? await bringWritings(library, kind) : await library.importFile(kind);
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

{#if item}
	{#key item.id}<ItemPage {item} items={menu(item)} />{/key}
{:else}
	<div class="page">
		{#if picked}
			{@const marks = picked}
			<PickBar count={marks.size} all={marks.size === shown.length} body={t(app.settings?.deletePermanently ? "library.deletePermanentBody" : "library.deleteBody")} onall={() => (marks.size === shown.length ? marks.clear() : shown.forEach(i => marks.add(i.id)))} ondelete={removePicked} onclose={() => (picked = null)} />
		{:else}
		<div class="tools">
			<SearchField label={t("common.search")} bind:value={query} />
			<Menu icon={shape.now.layout === "cards" ? "grid" : "list"} label={t("shape.label")} items={shape.items(shown.length ? () => (picked = new SvelteSet()) : undefined)} />
			{#if kind !== "sticker_pack"}<Button onclick={bring}>{t("side.fromFile")}</Button>{/if}
			<Button look="primary" onclick={create}><Icon name="plus" small />{t("library.create")}</Button>
		</div>
		{/if}
		{@render children?.()}
		{#if shown.length}
			<ul class={shape.now.layout} style:--width-tile={shape.tile} aria-label={t(`library.${plain(kind)}`)}>
				{#each shown as i (i.id)}
					<li class:off={!i.enabled} class:picked={picked?.has(i.id)}>
						<button type="button" aria-pressed={picked ? picked.has(i.id) : undefined} onclick={() => press(i)}><b>{i.name}</b>{#if shape.now.words && uses(i).length}<small>{uses(i).join(" · ")}</small>{/if}</button>
						{#if !picked}<span class="ends">{#if kind !== "preset" && kind !== "document"}<Switch label={t("side.use", { name: i.name })} checked={i.enabled} onchange={enabled => library.save(i, { enabled })} />{/if}
						<Menu label={t("stories.menu", { title: i.name })} items={menu(i)} /></span>{/if}
					</li>
				{/each}
			</ul>
		{:else}
			<EmptyState title={t(all.length ? "common.noMatch" : "library.empty")} />
		{/if}
	</div>
{/if}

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
		gap: var(--space-12);
	}
	.tools {
		display: flex;
		flex-wrap: wrap;
		gap: var(--space-8);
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
		gap: var(--space-4);
		margin: 0;
		padding: 0;
		list-style: none;
	}
	li {
		display: flex;
		align-items: center;
		gap: var(--space-8);
		padding-right: var(--space-8);
		border-radius: var(--radius-control);
		background-color: var(--color-card);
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
		padding: var(--space-12) var(--space-16);
		border: 0;
		border-radius: var(--radius-control);
		background: transparent;
		text-align: left;
	}
	li > button:hover {
		background-image: linear-gradient(var(--color-hover) 0 0);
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
	@media (max-width: 560px) {
		.tools > :global(button) {
			flex: 1;
		}
	}
</style>
