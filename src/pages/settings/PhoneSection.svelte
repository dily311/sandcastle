<script lang="ts">
	import { useApp } from "$/app/state.svelte";
	import { t } from "$/i18n/index.svelte";
	import Group from "./Group.svelte";
	import LinkRow from "./LinkRow.svelte";
	import PromptField from "./PromptField.svelte";
	import Section from "./Section.svelte";

	const { library } = useApp();
	$effect(() => void library.load());
	const keys = ["proactiveDm", "routine", "phoneProfile", "call", "transfer", "stickers", "handoffRecap"] as const;
</script>

<Section title={t("settings.phone")}>
	<Group><LinkRow tab="stickers" count={library.all("sticker_pack").length} /></Group>
	<Group title={t("prompts.title")}>
		{#each keys as name (name)}<PromptField {name} />{/each}
	</Group>
</Section>
