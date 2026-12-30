<script lang="ts">
	import { tick } from "svelte";
	import { MEMORY } from "$/app/router.svelte";
	import { useApp } from "$/app/state.svelte";
	import { t } from "$/i18n/index.svelte";
	import Button from "$/ui/Button.svelte";
	import Switch from "$/ui/Switch.svelte";
	import Group from "./Group.svelte";
	import LinkRow from "./LinkRow.svelte";
	import MediaRows from "./MediaRows.svelte";
	import MemoryGroup from "./MemoryGroup.svelte";
	import PromptField from "./PromptField.svelte";
	import Row from "./Row.svelte";
	import Section from "./Section.svelte";

	/** `item` names the part that was asked for. */
	let { item }: { item?: string } = $props();
	const app = useApp();
	let memory = $state<HTMLElement>();
	$effect(() => {
		// The page goes to its top first.
		if (item === MEMORY && memory) void tick().then(() => memory?.firstElementChild?.scrollIntoView?.({ block: "start" }));
	});
	const writing = ["ghostwrite", "continueReply", "regenerateReply", "aside", "agent", "cards", "variables", "bgm", "gameScene", "stageDirection"] as const;
	const remembering = ["memoryQuery", "recall", "notes", "memoryExtract", "memoryCompress", "chapterSummary"] as const;
	const narrators = ["author", "speakers", "narratorOmniscient", "narratorLimited", "narratorObserver", "narratorFirstPerson"] as const;
</script>

<Section title={t("settings.chat")}>
	{#if app.settings}
		<Group title={t("settings.convenience")}>
			<LinkRow tab="status" />
			<LinkRow tab="quick" />
			<LinkRow tab="regex" />
		</Group>
		<Group>
			<Row label={t("settings.storyCards")} help={t("settings.storyCardsHelp")}><div class="both"><Button aria-label={t("settings.manageOf", { name: t("settings.cards") })} onclick={() => app.router.go({ page: "settings", tab: "cards" })}>{t("side.manage")}</Button><Switch label={t("settings.storyCards")} checked={app.settings.storyCards} onchange={storyCards => app.change({ storyCards })} /></div></Row>
		</Group>
		<Group>
			<Row label={t("settings.game")} help={t("settings.gameHelp")}><Switch label={t("settings.game")} checked={app.settings.gameEnabled} onchange={gameEnabled => app.change({ gameEnabled })} /></Row>
		</Group>
		<Group><MediaRows kind="translation" /><PromptField name="translate" /></Group>
		<Group><MediaRows kind="speech" /></Group>
		<Group><MediaRows kind="image" /><PromptField name="imagePrompt" /></Group>
		<div class="memory" bind:this={memory}><MemoryGroup /></div>
		{#if app.transport.remote}<p class="note">{t("prompts.remote")}</p>{/if}
		<Group title={t("prompts.memory")}>
			{#each remembering as name (name)}<PromptField {name} />{/each}
		</Group>
		<Group title={t("prompts.writing")}>
			{#each writing as name (name)}<PromptField {name} />{/each}
		</Group>
		<Group title={t("prompts.narrators")}>
			{#each narrators as name (name)}<PromptField {name} />{/each}
		</Group>
	{/if}
</Section>

<style>
	.both {
		display: flex;
		align-items: center;
		gap: var(--space-12);
	}
	.memory {
		display: contents;
	}
	.note {
		color: var(--color-text-soft);
		font: var(--text-caption);
	}
	/* The title of the page lies over the top. */
	.memory > :global(h3) {
		scroll-margin-top: var(--space-64);
	}
</style>
