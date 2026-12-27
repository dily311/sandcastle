<script lang="ts">
	import type { ColorModeV1 } from "$/lib/bindings";
	import { type Dress, isBuiltIn, themes, wornId } from "$/app/appearance.svelte";
	import { pick, saveFile } from "$/app/files";
	import { useApp } from "$/app/state.svelte";
	import { paletteOf, themeFrom, themeOf } from "$/app/themes";
	import { PICTURED } from "$/lib/design/themes";
	import { t } from "$/i18n/index.svelte";
	import Button from "$/ui/Button.svelte";
	import Dialog from "$/ui/Dialog.svelte";
	import Icon from "$/ui/Icon.svelte";
	import type { MenuItem } from "$/ui/Menu.svelte";
	import { showError } from "$/ui/notices.svelte";
	import RadioGroup from "$/ui/RadioGroup.svelte";
	import Switch from "$/ui/Switch.svelte";
	import FontsGroup from "./FontsGroup.svelte";
	import Group from "./Group.svelte";
	import LookGroup from "./LookGroup.svelte";
	import Row from "./Row.svelte";
	import Section from "./Section.svelte";
	import ThemeGallery from "./ThemeGallery.svelte";
	import ThemePage from "./ThemePage.svelte";

	let { item }: { item?: string } = $props();
	const app = useApp();
	const { library } = app;
	const editing = $derived(library.all("theme").find(i => i.id === item));
	const modes: ColorModeV1[] = ["system", "light", "dark"];
	let removing = $state.raw<Dress | null>(null);

	const edit = (id: string) => app.router.go({ page: "settings", tab: "theme", item: id });
	/** What a theme decides. The app's own are read off the page, since they are style sheets. */
	function contentOf({ id, bubbles = false }: Dress) {
		const own = library.get(id);
		return own ? themeOf(own) : { light: paletteOf(id, "light"), dark: paletteOf(id, "dark"), bubbles };
	}
	const copy = (theme: Dress) => app.addTheme(t("stories.copyOf", { title: theme.name }), contentOf(theme));
	async function create() {
		const made = await app.addTheme(t("theme.new"), contentOf(themes()[0]));
		if (made) edit(made.id);
	}
	async function bring() {
		const [file] = await pick(".json", false);
		if (!file) return;
		const read = themeFrom(await file.text());
		if (!read) return showError(t("error.import", { file: file.name }), t("theme.notATheme"));
		await app.addTheme(read.name || file.name.replace(/\.json$/i, ""), read.theme);
	}
	async function send(theme: Dress) {
		try {
			await saveFile(`${theme.name.replace(/[\\/:*?"<>|]/g, "_")}.json`, new Blob([JSON.stringify({ name: theme.name, ...contentOf(theme) }, null, 2)], { type: "application/json" }));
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

{#if editing}
	{#key editing.id}<ThemePage item={editing} />{/key}
{:else}
	<Section title={t("settings.theme")} lead={t("settings.themeLead")}>
		{#if app.settings}
			<Group>
				<Row label={t("settings.mode")} help={t("settings.modeHelp")}>
					<RadioGroup
						label={t("settings.mode")}
						value={app.settings.colorMode}
						options={modes.map(value => ({ value, label: t(`settings.mode.${value}`), icon: value }))}
						onchange={colorMode => app.change({ colorMode })}
					/>
				</Row>
				{#if PICTURED.has(wornId(app.settings.theme))}<Row label={t("theme.picture")} help={t("theme.pictureHelp")}><Switch label={t("theme.picture")} checked={app.settings.themePicture} onchange={themePicture => app.change({ themePicture })} /></Row>{/if}
				{#if app.frame.window}<Row label={t("settings.frame")} help={t("settings.frameHelp")}><Switch label={t("settings.frame")} checked={app.settings.windowFrame} onchange={windowFrame => app.change({ windowFrame })} /></Row>{/if}
			</Group>
			<LookGroup settings={app.settings} />
			<FontsGroup />
			<Group title={t("settings.gallery")}>
				<div class="tools"><Button onclick={bring}>{t("side.fromFile")}</Button><Button look="primary" onclick={create}><Icon name="plus" small />{t("theme.new")}</Button></div>
				{#if app.notify?.disguiseMode}<p>{t("theme.disguised")}</p>{/if}
				<ThemeGallery value={wornId(app.settings.theme)} {menu} onchange={theme => app.change({ theme })} />
			</Group>
		{/if}
	</Section>
{/if}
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
	.tools {
		display: flex;
		justify-content: flex-end;
		gap: var(--space-8);
		padding-top: var(--space-12);
	}
	.confirm {
		display: flex;
		justify-content: flex-end;
		gap: var(--space-8);
	}
</style>
