<script lang="ts">
	import { untrack } from "svelte";
	import type { StoryRecordV1_Serialize as Story } from "$/lib/bindings";
	import { t } from "$/i18n/index.svelte";
	import { autosave } from "$/ui/autosave.svelte";
	import Button from "$/ui/Button.svelte";
	import Icon from "$/ui/Icon.svelte";
	import Select from "$/ui/Select.svelte";
	import Switch from "$/ui/Switch.svelte";
	import ThemeGallery from "$/pages/settings/ThemeGallery.svelte";
	import { themes } from "../appearance.svelte";
	import { entryStyles, isPlain, lookOf, PLAIN, skins, themeIdOf } from "../people";
	import { useApp } from "../state.svelte";
	import LookFields from "./LookFields.svelte";
	import Panel from "./Panel.svelte";

	let { story }: { story: Story } = $props();
	const app = useApp();
	const own = $derived(themes().find(x => x.id === themeIdOf(story))?.id ?? "");
	const saved = $derived(lookOf(story));
	let look = $state(untrack(() => ({ ...lookOf(story) })));

	function save() {
		if (JSON.stringify(look) === JSON.stringify(saved)) return;
		void app.patchStoryMeta(story.id, { look: isPlain(look) ? undefined : $state.snapshot(look) });
	}
	autosave(() => JSON.stringify(look), save);
</script>

<Panel>
	<section aria-label={t("settings.theme")}>
		{#if app.notify?.disguiseMode}<p class="note">{t("theme.disguised")}</p>{/if}
		<ThemeGallery value={own} app={app.settings?.theme ?? "sketchbook"} onchange={id => app.patchStoryMeta(story.id, { theme: id || undefined })} />
	</section>
	<hr />
	<section>
		<h2>{t("look.page")}</h2>
		<div class="row"><span>{t("look.style")}</span><Select label={t("look.style")} value={look.style} options={entryStyles.map(value => ({ value, label: t(`look.style.${value}`) }))} onchange={value => (look.style = value)} /></div>
		<div class="row"><span>{t("look.skin")}</span><Select label={t("look.skin")} value={look.skin} options={(["none", ...skins] as const).map(value => ({ value, label: t(`look.skin.${value}`) }))} onchange={value => (look.skin = value)} /></div>
		{#each ["faces", "petals", "marks", "pictures"] as const as part (part)}
			<div class="switch"><span aria-hidden="true">{t(`look.${part}`)}</span><Switch label={t(`look.${part}`)} checked={look[part]} onchange={on => (look[part] = on)} /></div>
		{/each}
	</section>
	<hr />
	<section><h2>{t("look.text")}</h2><LookFields bind:look /></section>
	<p class="note">{t("look.help")}</p>
	<Button disabled={isPlain(look)} onclick={() => (look = { ...PLAIN })}><Icon name="refresh" small />{t("common.reset")}</Button>
</Panel>

<style>
	.switch {
		display: flex;
		align-items: center;
		justify-content: space-between;
		font-size: var(--fs-secondary);
	}
</style>
