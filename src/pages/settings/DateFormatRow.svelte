<script lang="ts">
	import { useApp } from "$/app/state.svelte";
	import { language, t } from "$/i18n/index.svelte";
	import { validDateFormat } from "$/ui/dateFormat.svelte";
	import { displayDate } from "$/ui/time";
	import Button from "$/ui/Button.svelte";
	import TextField from "$/ui/TextField.svelte";
	import Row from "./Row.svelte";

	const app = useApp();
	let format = $state("");
	const saved = $derived(app.settings?.dateFormat ?? "");
	const valid = $derived(validDateFormat(format));
	const sample = $derived(displayDate(Date.now(), language(), { dateStyle: "medium" }, format));
	$effect(() => { format = saved; });
</script>

<Row field label={t("settings.dateFormat")} help={t("settings.dateFormatHelp")}>
	<div class="format">
		<TextField label={t("settings.dateFormat")} bare bind:value={format} placeholder={t("settings.dateFormatDefault")} maxlength={48} />
		<p aria-live="polite">{valid ? t("settings.dateFormatPreview", { date: sample }) : t("settings.dateFormatInvalid")}</p>
		<Button disabled={!valid || format.trim() === saved} onclick={() => app.change({ dateFormat: format.trim() })}>{t("settings.dateFormatApply")}</Button>
	</div>
</Row>

<style>
	.format {
		display: flex;
		flex-direction: column;
		gap: var(--space-4);
	}
	p {
		font: var(--text-caption);
		color: var(--color-text-soft);
	}
</style>