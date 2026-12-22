<script lang="ts">
	import type { LibraryItemV1_Serialize as Item, LibraryKindV1 as Kind } from "$/lib/bindings";
	import { saveFile } from "$/app/files";
	import { byName } from "$/app/listing.svelte";
	import { useApp } from "$/app/state.svelte";
	import Filters from "$/app/side/Filters.svelte";
	import { freshBlock, FIRST_WORDS } from "$/app/side/presets";
	import { t } from "$/i18n/index.svelte";
	import Button from "$/ui/Button.svelte";
	import Dialog from "$/ui/Dialog.svelte";
	import EmptyState from "$/ui/EmptyState.svelte";
	import Icon from "$/ui/Icon.svelte";
	import Menu, { type MenuItem } from "$/ui/Menu.svelte";
	import NameDialog from "$/ui/NameDialog.svelte";
	import { showError } from "$/ui/notices.svelte";
	import Switch from "$/ui/Switch.svelte";
	import TextField from "$/ui/TextField.svelte";
	import ItemPage from "./ItemPage.svelte";

	/** Everything that shapes how stories are written and shown. `lore` shows lorebooks alone. */
	let { lore = false, id }: { lore?: boolean; id: string | undefined } = $props();
	const app = useApp();
	const { library, router } = app;
	const kinds = ["preset", "regex", "sticker_pack", "status_panel", "story_card"] as const satisfies Kind[];
	const page = $derived(lore ? ("world" as const) : ("library" as const));
	let picked = $state<(typeof kinds)[number]>("preset");
	const kind = $derived<Kind>(lore ? "lorebook" : picked);
	const item = $derived(library.get(id));
	let query = $state("");
	const words = $derived(query.trim().toLocaleLowerCase());
	const all = $derived(library.all(kind).toSorted((a, b) => byName(a.name, b.name)));
	const shown = $derived(all.filter(i => i.name.toLocaleLowerCase().includes(words) || (lore && i.dataJson.toLocaleLowerCase().includes(words))));
	let renaming = $state.raw<Item | null>(null);
	let removing = $state.raw<Item | null>(null);

	$effect(() => void library.load().catch(error => showError(t("error.load"), error)));
	const whose = (i: Item) => (i.scope === "global" ? t("side.global") : i.scope === "character" ? app.person(i.scopeId)?.name : app.story(i.scopeId ?? "")?.title) ?? t("library.gone");
	const uses = (i: Item) => (i.kind === "preset" ? [] : [whose(i)]);
	const open = (i: Item) => router.go({ page, id: i.id });

	const first: Record<Kind, unknown> = {
		preset: { prompts: [{ ...freshBlock(t("preset.main")), identifier: "main", content: FIRST_WORDS }, { ...freshBlock(t("preset.history")), identifier: "chatHistory", marker: true }], promptOrder: ["main", "chatHistory"], temperature: null, maxTokens: null, topP: null, topK: null },
		lorebook: { entries: [] },
		regex: [],
		sticker_pack: { stickers: [] },
		status_panel: { variables: [], template: "" },
		story_card: { tag: "Note", description: "", attributes: [{ name: "title", description: "", default: "" }], template: '<Box tone="paper"><Text bold>{{title}}</Text>{{children}}</Box>' },
		quick_reply: { name: "", entries: [] },
		font: { faces: [] },
		theme: { light: {}, dark: {} },
	};
	async function create() {
		const made = await library.add(kind, t(`library.new.${kind === "quick_reply" || kind === "font" || kind === "theme" ? "preset" : kind}`), first[kind]);
		if (made) open(made);
	}
	async function bring() {
		const [made] = await library.importFile(kind);
		if (made) open(made);
	}
	async function send(i: Item) {
		try {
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
		if (id === gone.id) router.up({ page });
	}
</script>

{#if item}
	{#key item.id}<ItemPage {item} items={menu(item)} />{/key}
{:else}
	<div class="page">
		<div class="tools">
			<div class="search"><TextField label={t("common.search")} bare type="search" placeholder={t("common.search")} bind:value={query} /></div>
			{#if kind !== "sticker_pack"}<Button onclick={bring}>{t("side.fromFile")}</Button>{/if}
			<Button look="primary" onclick={create}><Icon name="plus" small />{t("library.create")}</Button>
		</div>
		{#if !lore}<Filters label={t("library.kinds")} value={picked} options={kinds.map(k => ({ value: k, label: t(`library.${k}`) }))} onchange={k => (picked = k)} /><p class="about">{t(`library.${picked}Help`)}</p>{/if}
		{#if shown.length}
			<ul aria-label={t(lore ? "nav.world" : `library.${picked}`)}>
				{#each shown as i (i.id)}
					<li class:off={!i.enabled}>
						<button type="button" onclick={() => open(i)}><b>{i.name}</b>{#if uses(i).length}<small>{uses(i).join(" · ")}</small>{/if}</button>
						{#if kind !== "preset"}<Switch label={t("side.use", { name: i.name })} checked={i.enabled} onchange={enabled => library.save(i, { enabled })} />{/if}
						<Menu label={t("stories.menu", { title: i.name })} items={menu(i)} />
					</li>
				{/each}
			</ul>
		{:else}
			<EmptyState title={t(all.length ? "common.noMatch" : "library.empty")} body={all.length ? undefined : t(lore ? "library.lorebookHelp" : `library.${picked}Help`)} />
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
		--field: var(--bg-sunken);
		display: flex;
		flex: 1;
		flex-direction: column;
		gap: var(--space-3);
		width: 100%;
		max-width: 50rem;
		margin: 0 auto;
		padding: var(--space-2) var(--space-5) var(--space-8);
	}
	.tools {
		display: flex;
		flex-wrap: wrap;
		gap: var(--space-2);
	}
	.search {
		flex: 1 1 12rem;
	}
	.about {
		color: var(--text-secondary);
		font-size: var(--fs-secondary);
	}
	ul {
		display: flex;
		flex-direction: column;
		gap: var(--space-1);
		margin: 0;
		padding: 0;
		list-style: none;
	}
	li {
		display: flex;
		align-items: center;
		gap: var(--space-2);
		padding-right: var(--space-2);
		border-radius: var(--radius-sm);
		background: var(--bg-sunken);
	}
	.off b {
		opacity: 0.55;
	}
	li > button {
		display: flex;
		flex: 1;
		flex-direction: column;
		min-width: 0;
		padding: var(--space-3) var(--space-4);
		border: 0;
		border-radius: var(--radius-sm);
		background: transparent;
		text-align: left;
	}
	li > button:hover {
		background: var(--bg-hover);
	}
	small {
		color: var(--text-secondary);
		font-size: var(--fs-caption);
	}
	.confirm {
		display: flex;
		justify-content: flex-end;
		gap: var(--space-2);
	}
</style>
