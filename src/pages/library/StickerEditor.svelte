<script lang="ts">
	import { drop } from "$/app/drop";
	import type { LibraryItemV1_Serialize as Item } from "$/lib/bindings";
	import { pick, stage } from "$/app/files";
	import { useApp } from "$/app/state.svelte";
	import { stickersOf, type Sticker } from "$/pages/story/rendered";
	import { t } from "$/i18n/index.svelte";
	import Button from "$/ui/Button.svelte";
	import Icon from "$/ui/Icon.svelte";
	import IconButton from "$/ui/IconButton.svelte";
	import { showError, showInfo } from "$/ui/notices.svelte";
	import Picture from "$/ui/Picture.svelte";

	let { item }: { item: Item } = $props();
	const { commands, library } = useApp();
	const stickers = $derived(stickersOf(item));
	let busy = $state(false);

	const save = (next: Sticker[]) => library.save(item, { dataJson: JSON.stringify({ stickers: next }) });
	const change = (at: number, patch: Partial<Sticker>) => save(stickers.map((s, i) => (i === at ? { ...s, ...patch } : s)));
	/** Names stand inside a tag in the message. */
	const clean = (label: string) => label.replace(/[<>/"\p{Cc}]/gu, " ").replace(/\s+/g, " ").trim();
	function rename(at: number, field: HTMLInputElement) {
		const label = clean(field.value);
		if (!label || stickers.some((s, i) => i !== at && s.label === label)) return void (field.value = stickers[at].label);
		void change(at, { label });
	}
	const ACCEPT = "image/*,.zip";
	async function add(given?: File[]) {
		const files = given ?? (await pick(ACCEPT, true));
		if (!files.length) return;
		busy = true;
		try {
			const sourcePaths: string[] = [];
			for (const file of files) sourcePaths.push(await stage(commands, file));
			const { skipped } = await commands.stickerPackImportV1({ packId: item.id, name: item.name, characterId: item.scope === "character" ? item.scopeId : null, sourcePaths });
			await library.load();
			if (skipped.length) showInfo(t("sticker.skipped", { count: String(skipped.length) }));
		} catch (error) {
			showError(t("error.picture"), error);
		}
		busy = false;
	}
</script>

<p {@attach drop(ACCEPT, add, { over: "[data-region=main]" })}>{t("library.sticker_packHelp")}</p>
<ul>
	{#each stickers as sticker, i (sticker.label)}
		<li>
			<div class="picture"><Picture sha256={sticker.blobSha256} /></div>
			<div class="words">
				<input aria-label={t("sticker.name")} value={sticker.label} maxlength="60" onchange={e => rename(i, e.currentTarget)} />
				<input aria-label={t("sticker.meaning", { name: sticker.label })} placeholder={t("sticker.meaningPlaceholder")} value={sticker.description} onchange={e => change(i, { description: e.currentTarget.value.trim() })} />
			</div>
			<IconButton icon="close" label={t("side.delete", { name: sticker.label })} onclick={() => save(stickers.filter((_, at) => at !== i))} />
		</li>
	{/each}
</ul>
<div><Button disabled={busy} onclick={() => add()}><Icon name="plus" small />{t(busy ? "people.importing" : "sticker.add")}</Button></div>

<style>
	p {
		color: var(--color-text-soft);
		font: var(--text-body);
	}
	ul {
		display: grid;
		grid-template-columns: repeat(auto-fill, minmax(17rem, 1fr));
		gap: var(--space-8);
		margin: 0;
		padding: 0;
		list-style: none;
	}
	li {
		display: flex;
		align-items: center;
		gap: var(--space-8);
		padding: var(--space-8);
		border-radius: var(--radius-control);
		background-color: var(--color-card);
		--color-input: var(--color-input-card);
	}
	.picture :global(img) {
		width: 4rem;
		height: 4rem;
		object-fit: contain;
	}
	.words {
		display: flex;
		flex: 1;
		flex-direction: column;
		gap: var(--space-4);
		min-width: 0;
	}
	input {
		width: 100%;
		padding: var(--space-4) var(--space-8);
		border: 0;
		border-radius: var(--radius-small);
		background: var(--color-input-card);
		font: var(--text-body);
	}
</style>
