<script lang="ts">
	import { untrack } from "svelte";
	import type { AppSettingsV1_Serialize as Settings } from "$/lib/bindings";
	import { FONTS } from "$/app/router.svelte";
	import { lookFrom, lookTo } from "$/app/side/look";
	import LookFields from "$/app/side/LookFields.svelte";
	import { useApp } from "$/app/state.svelte";
	import { t } from "$/i18n/index.svelte";
	import { autosave } from "$/ui/autosave.svelte";
	import Button from "$/ui/Button.svelte";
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
	const { library } = app;
	const places = ["appFontId", "textFontId", "monoFontId"] as const;
	/** The serif the app brings along, for stories. */
	const SERIF = "serif";
	const chosen = (place: (typeof places)[number]) => settings[place] || (place === "textFontId" && settings.textLook.serif ? SERIF : "");
	const fonts = $derived(library.all("font"));
	$effect(() => void library.load().catch(error => showError(t("error.load"), error)));

	function pickFont(place: (typeof places)[number], id: string) {
		if (place !== "textFontId") return void app.change({ [place]: id });
		void app.change({ textFontId: id === SERIF ? "" : id, textLook: { ...settings.textLook, serif: id === SERIF } });
	}
</script>

<Group>
	<Row label={t("fonts.title")} help={fonts.length ? t("fonts.count", { count: String(fonts.length) }) : t("fonts.empty")}>
		<Button aria-label={t("fonts.manage")} onclick={() => app.router.go({ page: "settings", tab: "theme", item: FONTS })}>{t("side.manage")}</Button>
	</Row>
	{#each places as place (place)}
		<Row label={t(`fonts.${place}`)}><div class="wide"><Picker label={t(`fonts.${place}`)} value={chosen(place)} options={[{ value: "", label: t("look.sans") }, ...(place === "textFontId" ? [{ value: SERIF, label: t("look.serif") }] : []), ...fonts.map(f => ({ value: f.id, label: f.name }))]} onchange={id => pickFont(place, id)} /></div></Row>
	{/each}
	<div class="look"><LookFields bind:look fonts={false} /></div>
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
		width: var(--width-options);
		max-width: 100%;
	}
</style>
