<script lang="ts">
	import { untrack } from "svelte";
	import type { StoryRecordV1_Serialize as Story } from "$/lib/bindings";
	import { t } from "$/i18n/index.svelte";
	import { autosave } from "$/ui/autosave.svelte";
	import Button from "$/ui/Button.svelte";
	import Dialog from "$/ui/Dialog.svelte";
	import Icon from "$/ui/Icon.svelte";
	import Switch from "$/ui/Switch.svelte";
	import { PICTURED } from "$/lib/design/themes";
	import { dressed, shownMode, themes, wornId } from "../appearance.svelte";
	import { isPlain, lookOf, PLAIN, themeIdOf } from "../people";
	import { useApp } from "../state.svelte";
	import LookFields from "./LookFields.svelte";
	import Picker from "$/ui/Picker.svelte";
	import ThemeSwatch from "$/ui/ThemeSwatch.svelte";

	let { story, onclose }: { story: Story; onclose: () => void } = $props();
	const app = useApp();
	const own = $derived(themes().find(x => x.id === themeIdOf(story))?.id ?? "");
	const saved = $derived(lookOf(story));
	let look = $state(untrack(() => ({ ...lookOf(story) })));

	function save() {
		if (JSON.stringify(look) === JSON.stringify(saved)) return;
		void app.patchStoryMeta(story.id, { look: isPlain(look) ? undefined : $state.snapshot(look) });
	}
	const worn = $derived(own || wornId(app.settings?.theme ?? ""));
	autosave(() => JSON.stringify(look), save);
</script>

{#snippet swatch(id: string)}<ThemeSwatch theme={dressed(id || wornId(app.settings?.theme ?? ""), shownMode())} />{/snippet}
<Dialog title={t("look.text")} {onclose}>
<div class="fields">
		{#if app.settings}<div class="row"><span>{t("settings.theme")}</span><Picker label={t("settings.theme")} value={own} lead={swatch} options={[{ value: "", label: t("look.appTheme") }, ...themes().map(x => ({ value: x.id, label: x.name }))]} onchange={id => app.patchStoryMeta(story.id, { theme: id || undefined })} /></div>{#if app.notify?.disguiseMode}<p class="note">{t("theme.disguised")}</p>{/if}{/if}
			<LookFields bind:look />
			<p class="note">{t("look.help")}</p>
			{#if !isPlain(look)}<div><Button onclick={() => (look = { ...PLAIN })}><Icon name="refresh" small />{t("common.reset")}</Button></div>{/if}
			{#if app.settings && PICTURED.has(worn)}
				<div class="line"><span aria-hidden="true">{t("theme.picture")}</span><Switch label={t("theme.picture")} checked={app.settings.themePicture} onchange={themePicture => app.change({ themePicture })} /></div>
				<p class="note">{t("look.everywhere")}</p>
			{/if}
		</div>
</Dialog>

<style>
	.fields {
		display: flex;
		flex-direction: column;
		gap: var(--space-12);
		font: var(--text-body);
	}
	.fields :global(.row) { display: grid; grid-template-columns: var(--width-label) minmax(0, 1fr); align-items: center; gap: var(--space-8); }
	.note { font: var(--text-caption); color: var(--color-text-soft); }
	.line {
		display: flex;
		align-items: center;
		justify-content: space-between;
		min-height: var(--height-property);
	}
</style>
