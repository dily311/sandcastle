<script lang="ts">
	import Fold from "./Fold.svelte";
	import { t } from "$/i18n/index.svelte";
	import Group from "./Group.svelte";
	import LinkRow from "./LinkRow.svelte";
	import PromptGroup from "./PromptGroup.svelte";
	import Section from "./Section.svelte";

	const keys = ["proactiveDm", "routine", "phoneProfile", "phoneFeed", "call", "transfer", "stickers", "handoffRecap"] as const;
</script>

<Section title={t("settings.phone")}>
	<Group><LinkRow tab="stickers" /><Fold title={t("settings.advanced")}><PromptGroup label={t("prompts.of.phone")} names={keys} /></Fold></Group>
</Section>
