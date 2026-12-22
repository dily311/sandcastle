<script lang="ts">
	import { t } from "$/i18n/index.svelte";
	import Group from "./Group.svelte";
	import PromptField from "./PromptField.svelte";
	import Section from "./Section.svelte";

	const keys = ["variables"] as const;
</script>

<Section title={t("settings.variables")} lead={t("settings.variablesLead")}>
	<Group title={t("prompts.title")}>
		{#each keys as name (name)}<PromptField {name} />{/each}
	</Group>
</Section>
