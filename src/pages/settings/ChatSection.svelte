<script lang="ts">
	import { useApp } from "$/app/state.svelte";
	import { t } from "$/i18n/index.svelte";
	import Select from "$/ui/Select.svelte";
	import Switch from "$/ui/Switch.svelte";
	import Group from "./Group.svelte";
	import MediaGroup from "./MediaGroup.svelte";
	import MessageLookGroup from "./MessageLookGroup.svelte";
	import PromptField from "./PromptField.svelte";
	import Row from "./Row.svelte";
	import Section from "./Section.svelte";

	const app = useApp();
	const writing = ["ghostwrite", "continueReply", "regenerateReply", "aside", "agent"] as const;
	const views = ["fold", "closed", "hidden"] as const;
	const narrators = ["author", "speakers", "narratorOmniscient", "narratorLimited", "narratorObserver", "narratorFirstPerson"] as const;
</script>

<Section title={t("settings.chat")} lead={t("settings.chatLead")}>
	{#if app.settings}
		<MessageLookGroup look={app.settings.messageLook} />
		<Group title={t("reasoning.title")}>
			<Row label={t("reasoning.view")} help={t(`reasoning.${app.settings.reasoning.view}Help`)}><Select label={t("reasoning.view")} value={app.settings.reasoning.view} options={views.map(value => ({ value, label: t(`reasoning.${value}`) }))} onchange={view => app.settings && app.change({ reasoning: { ...app.settings.reasoning, view } })} /></Row>
		</Group>
		<Group title={t("external.title")}>
			<Row label={t("external.show")} help={t("external.help")}><Switch label={t("external.show")} checked={app.settings.externalMedia} onchange={externalMedia => app.change({ externalMedia })} /></Row>
		</Group>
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
