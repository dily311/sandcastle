<script lang="ts">
	import { useApp } from "$/app/state.svelte";
	import { t } from "$/i18n/index.svelte";
	import Switch from "$/ui/Switch.svelte";
	import Group from "./Group.svelte";
	import MediaGroup from "./MediaGroup.svelte";
	import MessageLookGroup from "./MessageLookGroup.svelte";
	import PromptField from "./PromptField.svelte";
	import Row from "./Row.svelte";
	import Section from "./Section.svelte";

	const app = useApp();
	const writing = ["ghostwrite", "continueReply", "regenerateReply", "aside"] as const;
	const narrators = ["author", "speakers", "narratorOmniscient", "narratorLimited", "narratorObserver", "narratorFirstPerson"] as const;
</script>

<Section title={t("settings.chat")} lead={t("settings.chatLead")}>
	{#if app.settings}
		<MessageLookGroup look={app.settings.messageLook} />
		<MediaGroup kind="translation" title={t("media.translation")} />
		<Group title={t("settings.storyCards")}>
			<Row label={t("settings.storyCards")} help={t("settings.storyCardsHelp")}><Switch label={t("settings.storyCards")} checked={app.settings.storyCards} onchange={storyCards => app.change({ storyCards })} /></Row>
			<PromptField name="cards" />
		</Group>
		<Group title={t("prompts.writing")}>
			{#each writing as name (name)}<PromptField {name} />{/each}
		</Group>
		<Group title={t("prompts.narrators")}>
			{#each narrators as name (name)}<PromptField {name} />{/each}
		</Group>
	{/if}
</Section>
