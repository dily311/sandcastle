<script lang="ts">
	import { drop } from "$/app/drop";
	import { readNaiMetadata } from "$/app/naiMetadata";
	import { styleData, styleOf, wornStyle } from "$/app/imageStyles";
	import { useApp } from "$/app/state.svelte";
	import { t } from "$/i18n/index.svelte";
	import Button from "$/ui/Button.svelte";
	import EmptyState from "$/ui/EmptyState.svelte";
	import Icon from "$/ui/Icon.svelte";
	import { showError } from "$/ui/notices.svelte";
	import Picture from "$/ui/Picture.svelte";
	import Section from "./Section.svelte";
	import StylePage from "./StylePage.svelte";

	/** Every way pictures may be drawn, by an example of each. */
	let { item }: { item?: string } = $props();
	const app = useApp();
	const { library } = app;
	$effect(() => void library.load().catch(error => showError(t("error.load"), error)));
	const styles = $derived(library.styles());
	const media = $derived(app.settings?.media);
	const worn = $derived(media && wornStyle(styles, media));
	const editing = $derived(styles.find(s => s.id === item));
	const open = (id: string) => app.router.go({ page: "settings", tab: "styles", item: id });
	let busy = $state(false);
	/** Words that were typed before there was a list become the first one of it. */
	async function create() {
		const loose = media && !worn ? { text: media.imageStyle, negative: media.imageNegative } : { text: "", negative: "" };
		const made = await library.add("document", t("styles.new"), styleData({ ...loose, pictures: [] }));
		if (made) open(made.id);
	}
	async function createFromFiles(files: File[]) {
		if (!files.length || busy) return;
		busy = true;
		try {
			const pictures: string[] = [];
			for (const file of files) {
				const sha = await app.savePicture(file);
				if (sha && !pictures.includes(sha)) pictures.push(sha);
			}
			const first = files[0];
			const meta = first && /\.(png|webp)$/i.test(first.name) ? await readNaiMetadata(first).catch(() => null) : null;
			const title = first?.name.replace(/\.[^.]+$/, "").trim() || t("styles.new");
			const made = await library.add(
				"document",
				title,
				styleData({ text: "", negative: "", pictures, metadata: meta?.status === "found" ? meta.fields : [] }),
			);
			if (made) open(made.id);
		} finally {
			busy = false;
		}
	}
</script>

{#if editing}
	{#key editing.id}<StylePage item={editing} worn={worn?.id === editing.id} />{/key}
{:else}
	<Section title={t("settings.styles")} drop={drop("image/*", createFromFiles, { over: "[data-region=main]" })}>
		{#snippet actions()}<Button disabled={busy} onclick={create}><Icon name="plus" small />{t(busy ? "people.importing" : "styles.new")}</Button>{/snippet}
		{#if styles.length}
			<ul aria-label={t("settings.styles")}>
				{#each styles as style (style.id)}
					{@const { text, pictures } = styleOf(style)}
					<li>
						<div class="picture">{#if pictures.length}<Picture sha256={pictures[0]} />{:else}<Icon name="image" />{/if}</div>
						<button type="button" class="sc-press" onclick={() => open(style.id)}><b>{style.name}{#if style.id === worn?.id}<small>{t("styles.worn")}</small>{/if}</b><span>{text || t("styles.empty")}</span></button>
					</li>
				{/each}
			</ul>
		{:else}
			<EmptyState icon="image" title={t("styles.none")} body={t("styles.noneHelp")} />
		{/if}
	</Section>
{/if}

<style>
	ul {
		display: grid;
		grid-template-columns: repeat(auto-fill, minmax(var(--width-tile), 1fr));
		gap: var(--space-12);
		margin: 0;
		padding: 0;
		list-style: none;
	}
	li {
		position: relative;
		overflow: hidden;
		border-radius: var(--radius-card);
		background-color: var(--color-card);
	}
	.picture {
		display: grid;
		place-items: center;
		aspect-ratio: 1;
		overflow: hidden;
		color: var(--color-text-faint);
	}
	.picture :global(img) {
		width: 100%;
		height: 100%;
		object-fit: cover;
	}
	button {
		display: flex;
		flex-direction: column;
		width: 100%;
		padding: var(--space-10) var(--space-12);
		text-align: left;
	}
	/* The whole card opens it. */
	button::before {
		position: absolute;
		inset: 0;
		content: "";
	}
	b {
		display: flex;
		align-items: center;
		justify-content: space-between;
		gap: var(--space-8);
		font: var(--text-body-medium);
		overflow-wrap: anywhere;
	}
	small {
		flex: none;
		padding: var(--space-2) var(--space-6);
		border-radius: var(--radius-small);
		background-color: var(--color-accent-soft);
		color: var(--color-text);
		font: var(--text-caption-medium);
	}
	span {
		overflow: hidden;
		color: var(--color-text-soft);
		font: var(--text-caption);
		text-overflow: ellipsis;
		white-space: nowrap;
	}
</style>
