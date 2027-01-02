<script lang="ts">
	import { drop } from "$/app/drop";
	import { untrack } from "svelte";
	import type { LibraryItemV1_Serialize as Item } from "$/lib/bindings";
	import { pick } from "$/app/files";
	import { readNaiMetadata, type MetadataResult } from "$/app/naiMetadata";
	import { type ImageStyle, styleData, styleOf } from "$/app/imageStyles";
	import { useApp } from "$/app/state.svelte";
	import { t } from "$/i18n/index.svelte";
	import { autosave } from "$/ui/autosave.svelte";
	import Button from "$/ui/Button.svelte";
	import Dialog from "$/ui/Dialog.svelte";
	import Icon from "$/ui/Icon.svelte";
	import IconButton from "$/ui/IconButton.svelte";
	import ImageViewer from "$/ui/ImageViewer.svelte";
	import Picture from "$/ui/Picture.svelte";
	import TextField from "$/ui/TextField.svelte";
	import Fold from "./Fold.svelte";
	import Section from "./Section.svelte";

	/** One style. While it is worn, a change of its words is a change of what is drawn with. */
	let { item, worn }: { item: Item; worn: boolean } = $props();
	const app = useApp();
	const start = untrack(() => styleOf(item));
	let name = $state(untrack(() => item.name));
	let text = $state(start.text);
	let negative = $state(start.negative);
	let pictures = $state.raw(start.pictures);
	let metadata = $state.raw(start.metadata ?? []);
	let vibePicture = $state(start.vibePicture ?? null);
	let metadataStatus = $state<MetadataResult["status"] | null>(null);
	let reading = $state(false);
	let registering = $state(false);
	let busy = $state(false);
	let removing = $state(false);
	let large = $state<number | null>(null);
	const now = $derived<ImageStyle>({ text: text.trim(), negative: negative.trim(), pictures, metadata, vibePicture });
	const written = $derived(JSON.stringify([name.trim(), now]));
	let last = untrack(() => written);
	let gone = false;

	const wear = ({ text, negative }: { text: string; negative: string }) => app.change({ media: { ...app.settings!.media, imageStyle: text, imageNegative: negative } });
	async function save() {
		if (gone || written === last) return;
		const [before, using, style] = [last, worn, now];
		last = written;
		if (!(await app.library.save(item, { name: name.trim() || item.name, dataJson: JSON.stringify(styleData(style)) }))) return void (last = before);
		if (using && (style.text !== app.settings?.media.imageStyle || style.negative !== app.settings?.media.imageNegative)) await wear(style);
	}
	autosave(() => written, save);
	async function add(given?: File[]) {
		const files = given ?? (await pick("image/*", true));
		if (!files.length) return;
		busy = true;
		for (const file of files) {
			const sha = await app.savePicture(file);
			if (sha && !pictures.includes(sha)) pictures = [...pictures, sha];
		}
		busy = false;
		await save();
	}
	async function inspect() {
		if (reading) return;
		const [file] = await pick(".png,.webp,image/png,image/webp", false);
		if (!file) return;
		reading = true;
		try {
			const result = await readNaiMetadata(file);
			metadataStatus = result.status;
			if (result.status === "found") {
				metadata = result.fields;
				await save();
			}
		} finally { reading = false; }
	}
	async function registerVibe(given?: File[]) {
		if (registering) return;
		const [file] = given ?? (await pick("image/*", false));
		if (!file) return;
		registering = true;
		try {
			const sha = await app.savePicture(file);
			if (sha) {
				vibePicture = sha;
				await save();
			}
		} finally { registering = false; }
	}
	async function remove() {
		gone = true;
		if (worn) await wear({ text: "", negative: "" });
		await app.library.remove(item.id);
		app.router.up({ page: "settings", tab: "styles" });
	}
</script>

<Section title={item.name} drop={drop("image/*", add, { over: "[data-region=main]" })}>
	{#snippet actions()}
		<Button disabled={worn} onclick={async () => (await save(), await wear(now))}>{t(worn ? "styles.worn" : "styles.wear")}</Button>
		<IconButton icon="trash" label={t("side.delete", { name: item.name })} onclick={() => (removing = true)} />
	{/snippet}
	<TextField label={t("providers.name")} bind:value={name} />
	<TextField label={t("media.style")} rows={4} placeholder={t("media.stylePlaceholder")} bind:value={text} />
	<TextField label={t("media.negative")} rows={2} bind:value={negative} />
	<div class="examples dropzone" {@attach drop("image/*", add)}>
		<h3>{t("styles.examples")}</h3>
		<p>{t("styles.examplesHelp")}</p>
		{#if pictures.length}
			<ul aria-label={t("styles.examples")}>
				{#each pictures as sha, i (sha)}
					<li>
						<button type="button" class="open" aria-label={t("pictures.open", { name: `${item.name} ${i + 1}` })} onclick={() => (large = i)}><Picture sha256={sha} /></button>
						<div class="off"><IconButton icon="close" label={t("side.delete", { name: `${item.name} ${i + 1}` })} onclick={() => (pictures = pictures.filter(p => p !== sha))} /></div>
					</li>
				{/each}
			</ul>
		{/if}
		<div><Button disabled={busy} onclick={() => add()}><Icon name="plus" small />{t(busy ? "people.importing" : "styles.addPicture")}</Button></div>
	</div>
	<Fold title={t("settings.advancedOf", { name: "NovelAI" })} open={Boolean(start.metadata?.length || start.vibePicture)}>
		<div class="nai">
			<div class="examples dropzone" {@attach drop(".png,.webp,image/png,image/webp", async files => { const [file] = files; if (!file || reading) return; reading = true; try { const result = await readNaiMetadata(file); metadataStatus = result.status; if (result.status === "found") { metadata = result.fields; await save(); } } finally { reading = false; } }, { one: true })}>
				<h3>{t("styles.metadata")}</h3>
				<p>{t("styles.metadataHelp")}</p>
				{#if metadataStatus && metadataStatus !== "found"}<p role="status">{t("styles.metadata." + metadataStatus as "styles.metadata.missing" | "styles.metadata.unsupported" | "styles.metadata.invalid")}</p>{/if}
				{#if metadata.length}
					<dl aria-label={t("styles.metadata")}>
						{#each metadata as field (field.key)}
							<dt>{t("styles.metadataField." + field.key as "styles.metadataField.prompt")}</dt><dd>{field.text}</dd>
						{/each}
					</dl>
				{/if}
				<div class="tools"><Button disabled={reading} onclick={inspect}>{t(reading ? "people.importing" : "styles.readMetadata")}</Button>{#if metadata.length}<Button onclick={() => { metadata = []; metadataStatus = null; }}>{t("styles.clearMetadata")}</Button>{/if}</div>
			</div>
			<div class="examples dropzone" {@attach drop("image/*", registerVibe, { one: true })}>
				<h3>{t("styles.vibe")}</h3>
				<p>{t("styles.vibeHelp")}</p>
				{#if vibePicture}<div class="vibe"><Picture sha256={vibePicture} thumbnail /></div>{/if}
				<div class="tools"><Button disabled={registering} onclick={() => registerVibe()}>{t(registering ? "people.importing" : vibePicture ? "styles.changeVibe" : "styles.registerVibe")}</Button>{#if vibePicture}<Button onclick={() => (vibePicture = null)}>{t("styles.removeVibe")}</Button>{/if}</div>
			</div>
		</div>
	</Fold>
</Section>
{#if large !== null && pictures[large]}<ImageViewer shot={{ sha256: pictures[large], label: item.name }} at={large} total={pictures.length} onstep={by => (large = (large! + by + pictures.length) % pictures.length)} onclose={() => (large = null)} />{/if}
{#if removing}
	<Dialog title={t("people.deleteTitle", { name: item.name })} onclose={() => (removing = false)}>
		<p>{t(app.settings?.deletePermanently ? "library.deletePermanentBody" : "library.deleteBody")}</p>
		<div class="actions"><Button onclick={() => (removing = false)}>{t("common.cancel")}</Button><Button look="danger" onclick={remove}>{t("stories.deleteConfirm")}</Button></div>
	</Dialog>
{/if}

<style>
	.nai {
		display: flex;
		flex-direction: column;
		gap: var(--space-16);
		padding-top: var(--space-8);
	}
	.examples {
		display: flex;
		flex-direction: column;
		gap: var(--space-8);
	}
	.dropzone {
		padding: var(--space-12);
		border: var(--stroke-thin) dashed var(--color-line-strong);
		border-radius: var(--radius-control);
	}
	h3 {
		font: var(--text-body-strong);
	}
	p {
		color: var(--color-text-soft);
		font: var(--text-caption);
	}
	ul {
		display: grid;
		grid-template-columns: repeat(auto-fill, minmax(8rem, 1fr));
		gap: var(--space-8);
		margin: 0;
		padding: 0;
		list-style: none;
	}
	li {
		position: relative;
	}
	.open {
		display: block;
		width: 100%;
		aspect-ratio: 1;
		overflow: hidden;
		border-radius: var(--radius-control);
		background-color: var(--color-card);
	}
	.open :global(img) {
		width: 100%;
		height: 100%;
		object-fit: cover;
	}
	.off {
		position: absolute;
		top: var(--space-4);
		right: var(--space-4);
		border-radius: var(--radius-control);
		background-color: var(--color-main);
	}
	.tools {
		display: flex;
		flex-wrap: wrap;
		gap: var(--space-8);
	}
	dl {
		display: flex;
		flex-direction: column;
		gap: var(--space-4);
		margin: 0;
		padding: var(--space-8);
		border-radius: var(--radius-control);
		background: var(--color-card);
	}
	dt {
		font: var(--text-caption-medium);
		color: var(--color-text-soft);
	}
	dd {
		margin: 0 0 var(--space-8);
		font: var(--text-body);
		white-space: pre-wrap;
		overflow-wrap: anywhere;
		user-select: text;
	}
	.vibe {
		max-width: var(--width-tile);
		overflow: hidden;
		border-radius: var(--radius-control);
	}
	.vibe :global(img) {
		width: 100%;
	}
	.actions {
		display: flex;
		justify-content: flex-end;
		gap: var(--space-8);
	}
</style>
