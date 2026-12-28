<script lang="ts">
	import { t } from "$/i18n/index.svelte";
	import Group from "./Group.svelte";
	import LinkRow from "./LinkRow.svelte";
	import PromptField from "./PromptField.svelte";
	import Section from "./Section.svelte";

	const keys = ["proactiveDm", "routine", "phoneProfile", "call", "transfer", "stickers", "handoffRecap"] as const;
</script>

<Section title={t("settings.phone")}>
	<Group><LinkRow tab="stickers" /></Group>
	<Group title={t("prompts.title")}>
		{#each keys as name (name)}<PromptField {name} />{/each}
	</Group>
</Section>
