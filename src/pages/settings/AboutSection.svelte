<script lang="ts">
	import { useApp } from "$/app/state.svelte";
	import { t } from "$/i18n/index.svelte";
	import Button from "$/ui/Button.svelte";
	import Group from "./Group.svelte";
	import Row from "./Row.svelte";
	import Section from "./Section.svelte";

	const app = useApp();
</script>

<Section title={t("settings.about")} lead={t("settings.aboutLead")}>
	<Group>
		<Row label={t("settings.version")}>{app.tasks.health?.appVersion}</Row>
		<Row label={t("settings.diagnostics")} help={t("settings.diagnosticsHelp")}>
			<Button onclick={() => app.router.go({ page: "diagnostics" })}>{t("settings.open")}</Button>
		</Row>
	</Group>
</Section>
