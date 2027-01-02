<script lang="ts">
	import { useApp } from "$/app/state.svelte";
	import { language, t } from "$/i18n/index.svelte";
	import { validDateFormat } from "$/ui/dateFormat.svelte";
	import { displayDate } from "$/ui/time";
	import Button from "$/ui/Button.svelte";
	import Hint from "$/ui/Hint.svelte";
	import TextField from "$/ui/TextField.svelte";

	const app = useApp();
	let format = $state("");
	const saved = $derived(app.settings?.dateFormat ?? "");
	const valid = $derived(validDateFormat(format));
	const sample = $derived(displayDate(Date.now(), language(), { dateStyle: "medium" }, format));
	$effect(() => { format = saved; });
</script>

<div class="row">
	<div class="info">
		<span class="title"><b>{t("settings.dateFormat")}</b><Hint label={t("settings.dateFormat")} text={t("settings.dateFormatHelp")} /></span>
		<span class="preview" aria-live="polite">{valid ? t("settings.dateFormatPreview", { date: sample }) : t("settings.dateFormatInvalid")}</span>
	</div>
	<div class="controls">
		<div class="input"><TextField label={t("settings.dateFormat")} bare bind:value={format} placeholder={t("settings.dateFormatDefault")} maxlength={48} /></div>
		<Button disabled={!valid || format.trim() === saved} onclick={() => app.change({ dateFormat: format.trim() })}>{t("settings.dateFormatApply")}</Button>
	</div>
</div>

<style>
	.row {
		display: flex;
		flex-wrap: wrap;
		align-items: center;
		justify-content: space-between;
		gap: var(--space-8) var(--space-24);
		min-height: var(--height-setting);
		padding: var(--space-6) 0;
		border-top: var(--stroke-thin) solid var(--color-line);
	}
	.info {
		display: flex;
		flex: 1 1 10rem;
		flex-direction: column;
		gap: var(--space-2);
		min-width: 0;
	}
	.title {
		display: inline-flex;
		align-items: center;
		gap: var(--space-4);
	}
	b {
		font: var(--text-body);
	}
	.preview {
		color: var(--color-text-soft);
		font: var(--text-caption);
	}
	.controls {
		display: flex;
		align-items: center;
		gap: var(--space-8);
		width: var(--width-options);
		max-width: 100%;
	}
	.input {
		flex: 1;
		min-width: 0;
	}
	:global(:root[data-size="small"]) .controls {
		width: 100%;
	}
</style>
