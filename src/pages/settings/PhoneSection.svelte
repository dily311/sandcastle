<script lang="ts">
	import { t } from "$/i18n/index.svelte";
	import Group from "./Group.svelte";
	import LinkRow from "./LinkRow.svelte";
	import PromptGroup from "./PromptGroup.svelte";
	import Section from "./Section.svelte";

	const keys = ["proactiveDm", "routine", "phoneProfile", "phoneFeed", "call", "transfer", "stickers", "handoffRecap"] as const;
</script>

<Section title={t("settings.phone")}>
	<Group><LinkRow tab="stickers" /><PromptGroup label={t("prompts.of.phone")} names={keys} /></Group>
</Section>
