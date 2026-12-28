<script lang="ts">
	import { useApp } from "$/app/state.svelte";
	import { t } from "$/i18n/index.svelte";
	import Button from "$/ui/Button.svelte";
	import Select from "$/ui/Select.svelte";
	import Group from "./Group.svelte";
	import Row from "./Row.svelte";
	import Section from "./Section.svelte";

	const app = useApp();
</script>

<Section title={t("settings.general")}>
	{#if app.settings}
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
		<Group title={t("settings.info")}>
			<Row label={t("settings.version")}>{app.tasks.health?.appVersion}</Row>
			<Row label={t("settings.diagnostics")} help={t("settings.diagnosticsHelp")}>
				<Button onclick={() => app.router.go({ page: "diagnostics" })}>{t("settings.open")}</Button>
			</Row>
		</Group>
	{/if}
</Section>
