<script lang="ts">
	import type { LibraryItemV1_Serialize as Item } from "$/lib/bindings";
	import { pick, stage } from "$/app/files";
	import { useApp } from "$/app/state.svelte";
	import { t } from "$/i18n/index.svelte";
	import Button from "$/ui/Button.svelte";
	import Icon from "$/ui/Icon.svelte";
	import IconButton from "$/ui/IconButton.svelte";
	import { showError } from "$/ui/notices.svelte";
	import Select from "$/ui/Select.svelte";
	import Group from "./Group.svelte";
	import Row from "./Row.svelte";

	const app = useApp();
	const { commands, library } = app;
	const places = ["appFontId", "textFontId", "monoFontId"] as const;
	const fonts = $derived(library.all("font"));
	let busy = $state(false);
	$effect(() => void library.load().catch(error => showError(t("error.load"), error)));

	async function add() {
		const files = await pick(".ttf,.otf,.woff,.woff2,.zip", true);
		if (!files.length) return;
		busy = true;
		try {
			const paths: string[] = [];
			for (const file of files) paths.push(await stage(commands, file));
			await commands.fontImportV1(paths);
			await library.load();
		} catch (error) {
			showError(t("fonts.failed"), error);
		}
		busy = false;
	}
	function pickFont(place: (typeof places)[number], id: string) {
		const serif = place === "textFontId" && id && app.settings?.textLook.serif;
		void app.change({ [place]: id, ...(serif ? { textLook: { ...app.settings!.textLook, serif: false } } : {}) });
	}
	async function remove(font: Item) {
		for (const place of places) if (app.settings?.[place] === font.id) await app.change({ [place]: "" });
		await library.remove(font.id);
	}
</script>

<Group title={t("fonts.title")}>
	{#each places as place (place)}
		<Row label={t(`fonts.${place}`)}><div class="wide"><Select fill label={t(`fonts.${place}`)} value={app.settings?.[place] ?? ""} options={[{ value: "", label: t("fonts.builtIn") }, ...fonts.map(f => ({ value: f.id, label: f.name }))]} onchange={id => pickFont(place, id)} /></div></Row>
	{/each}
	{#each fonts as font (font.id)}
		<div class="font"><span>{font.name}</span><IconButton icon="close" label={t("side.delete", { name: font.name })} onclick={() => remove(font)} /></div>
	{/each}
	<div class="add"><Button disabled={busy} onclick={add}><Icon name="plus" small />{t(busy ? "people.importing" : "fonts.add")}</Button></div>
</Group>

<style>
	.wide {
		width: 14rem;
	}
	.font {
		display: flex;
		align-items: center;
		justify-content: space-between;
		font-size: var(--fs-secondary);
	}
	.add {
		padding: var(--space-2) 0 var(--space-3);
		--bg-sunken: var(--bg-main);
	}
</style>
