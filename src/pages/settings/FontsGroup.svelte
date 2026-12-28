<script lang="ts">
	import { drop } from "$/app/drop";
	import { untrack } from "svelte";
	import type { AppSettingsV1_Serialize as Settings, LibraryItemV1_Serialize as Item } from "$/lib/bindings";
	import { pick, stage } from "$/app/files";
	import { lookFrom, lookTo } from "$/app/side/look";
	import LookFields from "$/app/side/LookFields.svelte";
	import { useApp } from "$/app/state.svelte";
	import { t } from "$/i18n/index.svelte";
	import { autosave } from "$/ui/autosave.svelte";
	import Button from "$/ui/Button.svelte";
	import Icon from "$/ui/Icon.svelte";
	import IconButton from "$/ui/IconButton.svelte";
	import { showError } from "$/ui/notices.svelte";
	import Picker from "$/ui/Picker.svelte";
	import Group from "./Group.svelte";
	import Row from "./Row.svelte";

	/** The fonts of the app, and how the text of every story stands that has no look of its own. */
	let { settings }: { settings: Settings } = $props();
	const app = useApp();
	const saved = $derived(lookFrom(settings.textLook));
	const serif = $derived(saved.font);
	let look = $state(untrack(() => lookFrom(settings.textLook)));
	$effect(() => void (look.font = serif));
	autosave(
		() => JSON.stringify(look),
		() => void (JSON.stringify(look) !== JSON.stringify(saved) && app.change({ textLook: lookTo(look) })),
	);
	const { commands, library } = app;
	const places = ["appFontId", "textFontId", "monoFontId"] as const;
	/** The serif the app brings along, for stories. */
	const SERIF = "serif";
	const chosen = (place: (typeof places)[number]) => settings[place] || (place === "textFontId" && settings.textLook.serif ? SERIF : "");
	const fonts = $derived(library.all("font"));
	let busy = $state(false);
	$effect(() => void library.load().catch(error => showError(t("error.load"), error)));

	const ACCEPT = ".ttf,.otf,.woff,.woff2,.zip";
	async function add(given?: File[]) {
		const files = given ?? (await pick(ACCEPT, true));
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
		if (place !== "textFontId") return void app.change({ [place]: id });
		void app.change({ textFontId: id === SERIF ? "" : id, textLook: { ...settings.textLook, serif: id === SERIF } });
	}
	async function remove(font: Item) {
		for (const place of places) if (app.settings?.[place] === font.id) await app.change({ [place]: "" });
		await library.remove(font.id);
	}
</script>

<Group title={t("fonts.title")}>
	{#each places as place (place)}
		<Row label={t(`fonts.${place}`)}><div class="wide"><Picker label={t(`fonts.${place}`)} value={chosen(place)} options={[{ value: "", label: t("look.sans") }, ...(place === "textFontId" ? [{ value: SERIF, label: t("look.serif") }] : []), ...fonts.map(f => ({ value: f.id, label: f.name }))]} onchange={id => pickFont(place, id)} /></div></Row>
	{/each}
	<div class="look"><LookFields bind:look fonts={false} /></div>
	{#each fonts as font (font.id)}
		<div class="font"><span>{font.name}</span><IconButton icon="close" label={t("side.delete", { name: font.name })} onclick={() => remove(font)} /></div>
	{/each}
	<div class="add" {@attach drop(ACCEPT, add, { over: "[data-region=main]" })}><Button disabled={busy} onclick={() => add()}><Icon name="plus" small />{t(busy ? "people.importing" : "fonts.add")}</Button></div>
</Group>

<style>
	.look {
		display: flex;
		flex-direction: column;
		gap: var(--space-12);
		padding: var(--space-12) 0;
		border-top: var(--stroke-thin) solid var(--color-line);
	}
	.wide {
		width: 14rem;
	}
	.font {
		display: flex;
		align-items: center;
		justify-content: space-between;
		font: var(--text-body);
	}
	.add {
		padding: var(--space-8) 0 var(--space-12);
	}
</style>
