<script lang="ts">
	import { themes } from "$/app/appearance.svelte";
	import { useApp } from "$/app/state.svelte";
	import { t } from "$/i18n/index.svelte";
	import Button from "$/ui/Button.svelte";
	import Select from "$/ui/Select.svelte";
	import Switch from "$/ui/Switch.svelte";
	import TextField from "$/ui/TextField.svelte";
	import Group from "./Group.svelte";
	import Row from "./Row.svelte";
	import Section from "./Section.svelte";

	const app = useApp();
	const notify = $derived(app.notify);
	const saveWords = (key: "disguiseTitle" | "disguiseBody") => (e: Event) => void app.changeNotify({ [key]: (e.currentTarget as HTMLInputElement).value });
</script>

<Section title={t("settings.general")} lead={t("settings.generalLead")}>
	{#if app.settings && notify}
		<Group>
			<Row label={t("settings.language")} help={t("settings.languageHelp")}>
				<Select
					label={t("settings.language")}
					value={app.settings.language}
					options={[
						{ value: "ko", label: "한국어" },
						{ value: "en", label: "English" },
					]}
					onchange={language => app.change({ language })}
				/>
			</Row>
		</Group>
		<Group>
			<Row label={t("notify.disguise")} help={t("notify.disguiseHelp")}><Switch label={t("notify.disguise")} checked={notify.disguiseMode} onchange={disguiseMode => app.changeNotify({ disguiseMode })} /></Row>
			{#if notify.disguiseMode}
				<Row label={t("notify.disguiseTheme")}><Select label={t("notify.disguiseTheme")} value={app.settings.disguiseTheme} options={themes().map(x => ({ value: x.id, label: x.name }))} onchange={disguiseTheme => app.change({ disguiseTheme })} /></Row>
				<div class="words">
					<TextField label={t("notify.disguiseTitle")} value={notify.disguiseTitle} onchange={saveWords("disguiseTitle")} />
					<TextField label={t("notify.disguiseBody")} value={notify.disguiseBody} onchange={saveWords("disguiseBody")} />
				</div>
			{/if}
		</Group>
		<Group title={t("settings.info")}>
			<Row label={t("settings.version")}>{app.tasks.health?.appVersion}</Row>
			<Row label={t("settings.diagnostics")} help={t("settings.diagnosticsHelp")}>
				<Button onclick={() => app.router.go({ page: "diagnostics" })}>{t("settings.open")}</Button>
			</Row>
		</Group>
	{/if}
</Section>

<style>
	.words {
		display: flex;
		flex-direction: column;
		gap: var(--space-12);
		padding-bottom: var(--space-12);
	}
</style>
