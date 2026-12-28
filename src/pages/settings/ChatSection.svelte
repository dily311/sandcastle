<script lang="ts">
	import { useApp } from "$/app/state.svelte";
	import { t } from "$/i18n/index.svelte";
	import Switch from "$/ui/Switch.svelte";
	import Group from "./Group.svelte";
	import LinkRow from "./LinkRow.svelte";
	import MediaGroup from "./MediaGroup.svelte";
	import PromptField from "./PromptField.svelte";
	import Row from "./Row.svelte";
	import Section from "./Section.svelte";

	const app = useApp();
	$effect(() => void app.library.load());
	const media = ["translation", "speech", "image"] as const;
	const writing = ["ghostwrite", "continueReply", "regenerateReply", "aside", "agent", "cards", "variables"] as const;
	const narrators = ["author", "speakers", "narratorOmniscient", "narratorLimited", "narratorObserver", "narratorFirstPerson"] as const;
</script>

<Section title={t("settings.chat")}>
	{#if app.settings}
		<Group>
			<LinkRow tab="status" count={app.library.all("status_panel").length} />
			<LinkRow tab="quick" count={app.library.all("quick_reply").length} />
			<LinkRow tab="regex" count={app.library.all("regex").length} />
		</Group>
		<Group title={t("settings.storyCards")}>
			<Row label={t("settings.storyCards")} help={t("settings.storyCardsHelp")}><Switch label={t("settings.storyCards")} checked={app.settings.storyCards} onchange={storyCards => app.change({ storyCards })} /></Row>
			<LinkRow tab="cards" count={app.library.all("story_card").length} />
		</Group>
		{#each media as kind (kind)}<MediaGroup {kind} title={t(`media.${kind}`)} />{/each}
		<Group title={t("prompts.writing")}>
			{#each writing as name (name)}<PromptField {name} />{/each}
		</Group>
		<Group title={t("prompts.narrators")}>
			{#each narrators as name (name)}<PromptField {name} />{/each}
		</Group>
	{/if}
</Section>
