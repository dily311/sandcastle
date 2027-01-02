<script lang="ts">
	import { dressed, shownMode, themes } from "$/app/appearance.svelte";
	import { useApp } from "$/app/state.svelte";
	import { t } from "$/i18n/index.svelte";
	import Picker from "$/ui/Picker.svelte";
	import Switch from "$/ui/Switch.svelte";
	import TextField from "$/ui/TextField.svelte";
	import ThemeSwatch from "$/ui/ThemeSwatch.svelte";
	import Row from "./Row.svelte";

	/** Makes the app pass for something else, on screen and in what it announces. */
	const app = useApp();
	const notify = $derived(app.notify);
	const saveWords = (key: "disguiseTitle" | "disguiseBody") => (e: Event) => void app.changeNotify({ [key]: (e.currentTarget as HTMLInputElement).value });
</script>

{#snippet swatch(id: string)}<ThemeSwatch theme={dressed(id, shownMode())} />{/snippet}

{#if app.settings && notify}
	<Row label={t("notify.disguise")} help={t("notify.disguiseHelp")}><Switch label={t("notify.disguise")} checked={notify.disguiseMode} onchange={disguiseMode => app.changeNotify({ disguiseMode })} /></Row>
	{#if notify.disguiseMode}
		<Row field label={t("notify.disguiseTheme")}><Picker label={t("notify.disguiseTheme")} value={app.settings.disguiseTheme} lead={swatch} options={themes().map(x => ({ value: x.id, label: x.name }))} onchange={disguiseTheme => app.change({ disguiseTheme })} /></Row>
		<div class="words">
			<TextField label={t("notify.disguiseTitle")} value={notify.disguiseTitle} onchange={saveWords("disguiseTitle")} />
			<TextField label={t("notify.disguiseBody")} value={notify.disguiseBody} onchange={saveWords("disguiseBody")} />
		</div>
	{/if}
{/if}

<style>
	.words {
		display: flex;
		flex-direction: column;
		gap: var(--space-12);
		padding: var(--space-8) 0 var(--space-12);
		border-top: var(--stroke-thin) solid var(--color-line);
	}
</style>
