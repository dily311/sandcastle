<script lang="ts">
	import { untrack } from "svelte";
	import type { StoryRecordV1_Serialize as Story } from "$/lib/bindings";
	import { t } from "$/i18n/index.svelte";
	import { autosave } from "$/ui/autosave.svelte";
	import Button from "$/ui/Button.svelte";
	import Icon from "$/ui/Icon.svelte";
	import Picker from "$/ui/Picker.svelte";
	import Select from "$/ui/Select.svelte";
	import StylePicture from "$/ui/StylePicture.svelte";
	import Switch from "$/ui/Switch.svelte";
	import ThemeSwatch from "$/ui/ThemeSwatch.svelte";
	import { PICTURED } from "$/lib/design/themes";
	import { dressed, shownMode, themes, wornId } from "../appearance.svelte";
	import { GALLERY } from "../router.svelte";
	import { isPlain, lookOf, phoneBubbles, phoneFills, PLAIN, themeIdOf } from "../people";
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
	const worn = $derived(own || wornId(app.settings?.theme ?? ""));
	const phone = $derived(app.phoneLook(story.personaId));
	const modes = ["system", "light", "dark"] as const;
	const styles = ["theme", "plain", "card", "bubble", "stage", "script"] as const;
	const speeches = ["plain", "bar", "underline", "bold"] as const;
	const names = ["plain", "line", "marker"] as const;
	const drawn = { theme: "novel", plain: "novel", card: "card", bubble: "messenger", stage: "stage", script: "script" } as const;
	autosave(() => JSON.stringify(look), save);
</script>

{#snippet swatch(id: string)}<ThemeSwatch theme={dressed(id || wornId(app.settings?.theme ?? ""), shownMode())} />{/snippet}
{#snippet shape(style: string)}<StylePicture name={drawn[style as keyof typeof drawn]} />{/snippet}
{#snippet speech(mark: string)}<StylePicture name="speech-{mark}" />{/snippet}
{#snippet fill(name: string)}<StylePicture {name} />{/snippet}

<Panel>
	{#if app.settings}
		{@const { colorMode, themePicture, messageLook } = app.settings}
		<section aria-label={t("settings.theme")}>
			<h2>{t("settings.theme")}</h2>
			{#if app.notify?.disguiseMode}<p class="note">{t("theme.disguised")}</p>{/if}
			<div class="row"><span aria-hidden="true">{t("settings.theme")}</span><div class="control"><Picker label={t("settings.theme")} value={own} lead={swatch} options={[{ value: "", label: t("look.appTheme") }, ...themes().map(x => ({ value: x.id, label: x.name }))]} onchange={id => app.patchStoryMeta(story.id, { theme: id || undefined })} /><Button onclick={() => app.router.go({ page: "settings", tab: "theme", item: GALLERY })}>{t("side.manage")}</Button></div></div>
			<div class="row"><span aria-hidden="true">{t("settings.mode")}</span><Select label={t("settings.mode")} value={colorMode} options={modes.map(value => ({ value, label: t(`settings.mode.${value}`) }))} onchange={colorMode => app.change({ colorMode })} /></div>
			{#if PICTURED.has(worn)}<div class="line"><span aria-hidden="true">{t("theme.picture")}</span><Switch label={t("theme.picture")} checked={themePicture} onchange={themePicture => app.change({ themePicture })} /></div>{/if}
		</section>
		<hr />
		<section aria-label={t("look.text")}>
			<h2>{t("look.text")}</h2>
			<LookFields bind:look />
			<p class="note">{t("look.help")}</p>
			{#if !isPlain(look)}<div><Button onclick={() => (look = { ...PLAIN })}><Icon name="refresh" small />{t("common.reset")}</Button></div>{/if}
		</section>
		<hr />
		<section aria-label={t("messages.title")}>
			<h2>{t("messages.title")}</h2>
			<div class="row"><span aria-hidden="true">{t("messages.shape")}</span><Picker label={t("messages.style")} value={messageLook.style} lead={shape} options={styles.map(value => ({ value, label: t(`messages.style.${value}`) }))} onchange={style => app.change({ messageLook: { ...messageLook, style: style as (typeof styles)[number] } })} /></div>
			<div class="row"><span aria-hidden="true">{t("messages.speech")}</span><Picker label={t("messages.speech")} value={messageLook.speech} lead={speech} options={speeches.map(value => ({ value, label: t(`messages.speech.${value}`) }))} onchange={mark => app.change({ messageLook: { ...messageLook, speech: mark as (typeof speeches)[number] } })} /></div>
			<div class="row"><span aria-hidden="true">{t("messages.names")}</span><Select label={t("messages.names")} value={messageLook.names} options={names.map(value => ({ value, label: t(`messages.names.${value}`) }))} onchange={names => app.change({ messageLook: { ...messageLook, names } })} /></div>
		</section>
		{#if story.personaId}
			{@const persona = story.personaId}
			<hr />
			<section aria-label={t("look.phone")}>
				<h2>{t("look.phone")}</h2>
				<div class="row"><span aria-hidden="true">{t("look.bubbleShape")}</span><Select label={t("phoneSettings.bubbles")} value={phone.bubbles} options={phoneBubbles.map(value => ({ value, label: t(`phoneSettings.bubbles.${value}`) }))} onchange={bubbles => app.changePhoneLook(persona, { bubbles })} /></div>
				<div class="row"><span aria-hidden="true">{t("phoneSettings.fill")}</span><Picker label={t("phoneSettings.fill")} value={phone.fill} lead={fill} options={phoneFills.map(value => ({ value, label: t(`phoneSettings.fill.${value}`) }))} onchange={fill => app.changePhoneLook(persona, { fill: fill as (typeof phoneFills)[number] })} /></div>
				<div class="line"><span aria-hidden="true">{t("phoneSettings.tail")}</span><Switch label={t("phoneSettings.tail")} checked={phone.tail} onchange={tail => app.changePhoneLook(persona, { tail })} /></div>
			</section>
		{/if}
		<p class="note">{t("look.everywhere")}</p>
	{/if}
</Panel>

<style>
	.control {
		gap: var(--space-8);
	}
	.line {
		display: flex;
		align-items: center;
		justify-content: space-between;
		min-height: var(--height-property);
	}
</style>
