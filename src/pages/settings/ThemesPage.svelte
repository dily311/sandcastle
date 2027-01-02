<script lang="ts">
	import { drop } from "$/app/drop";
	import { type Dress, isBuiltIn, themes, wornId } from "$/app/appearance.svelte";
	import { pick, saveFile } from "$/app/files";
	import { useApp } from "$/app/state.svelte";
	import { paletteOf, themeFrom, themeOf } from "$/app/themes";
	import { t } from "$/i18n/index.svelte";
	import { ensureThemeLoaded } from "$/lib/design/themes/load";
	import Button from "$/ui/Button.svelte";
	import Dialog from "$/ui/Dialog.svelte";
	import Icon from "$/ui/Icon.svelte";
	import type { MenuItem } from "$/ui/Menu.svelte";
	import { showError } from "$/ui/notices.svelte";
	import Section from "./Section.svelte";
	import ThemeGallery from "./ThemeGallery.svelte";

	/** Every theme, to be worn, made, brought in, and changed. */
	const app = useApp();
	const { library } = app;
	let removing = $state.raw<Dress | null>(null);

	const edit = (id: string) => app.router.go({ page: "settings", tab: "theme", item: id });
	/** What a theme decides. The app's own are read off the page, since they are style sheets, once both of their sheets are there. */
	async function contentOf({ id, bubbles = false }: Dress) {
		const own = library.get(id);
		if (own) return themeOf(own);
		await ensureThemeLoaded(id);
		return { light: paletteOf(id, "light"), dark: paletteOf(id, "dark"), bubbles };
	}
	const copy = async (theme: Dress) => app.addTheme(t("stories.copyOf", { title: theme.name }), await contentOf(theme));
	async function create() {
		const made = await app.addTheme(t("theme.new"), await contentOf(themes()[0]));
		if (made) edit(made.id);
	}
	async function bring(given?: File[]) {
		const [file] = given ?? (await pick(".json", false));
		if (!file) return;
		const read = themeFrom(await file.text());
		if (!read) return showError(t("error.import", { file: file.name }), t("theme.notATheme"));
		await app.addTheme(read.name || file.name.replace(/\.json$/i, ""), read.theme);
	}
	async function send(theme: Dress) {
		try {
			await saveFile(`${theme.name.replace(/[\\/:*?"<>|]/g, "_")}.json`, new Blob([JSON.stringify({ name: theme.name, ...(await contentOf(theme)) }, null, 2)], { type: "application/json" }));
		} catch (error) {
			showError(t("error.export"), error);
		}
	}
	const menu = (theme: Dress): MenuItem[] => [
		...(isBuiltIn(theme.id) ? [] : [{ label: t("theme.edit"), icon: "edit" as const, run: () => edit(theme.id) }]),
		{ label: t("library.copy"), icon: "copy", run: () => void copy(theme) },
		{ label: t("menu.export"), icon: "download", run: () => void send(theme) },
		...(isBuiltIn(theme.id) ? [] : [{ label: t("stories.delete"), icon: "trash" as const, danger: true, separated: true, run: () => void (removing = theme) }]),
	];
	async function remove() {
		const gone = removing!;
		removing = null;
		await app.removeTheme(gone.id);
	}
</script>

<Section title={t("settings.gallery")} drop={drop(".json", bring, { over: "[data-region=main]", one: true })}>
	{#snippet actions()}<Button onclick={() => bring()}>{t("side.fromFile")}</Button><Button look="primary" onclick={create}><Icon name="plus" small />{t("theme.new")}</Button>{/snippet}
	{#if app.settings}
		{#if app.notify?.disguiseMode}<p>{t("theme.disguised")}</p>{/if}
		<ThemeGallery value={wornId(app.settings.theme)} {menu} onchange={theme => app.change({ theme })} />
	{/if}
</Section>
{#if removing}
	<Dialog title={t("people.deleteTitle", { name: removing.name })} onclose={() => (removing = null)}>
		<p>{t(app.settings?.deletePermanently ? "theme.deletePermanentBody" : "theme.deleteBody")}</p>
		<div class="confirm"><Button onclick={() => (removing = null)}>{t("common.cancel")}</Button><Button look="danger" onclick={remove}>{t("stories.deleteConfirm")}</Button></div>
	</Dialog>
{/if}

<style>
	p {
		color: var(--color-text-soft);
		font: var(--text-body);
	}
	.confirm {
		display: flex;
		justify-content: flex-end;
		gap: var(--space-8);
	}
</style>
