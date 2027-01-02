<script lang="ts">
	import type { StoryRecordV1_Serialize as Story } from "$/lib/bindings";
	import { useApp } from "$/app/state.svelte";
	import { t } from "$/i18n/index.svelte";
	import EmptyState from "$/ui/EmptyState.svelte";
	import AgentView from "./AgentView.svelte";
	import StoryAssistantView from "./StoryAssistantView.svelte";
	import StoryShell from "./StoryShell.svelte";

	let { story }: { story: Story | undefined } = $props();
	const app = useApp();
</script>

{#if story}
	{#key story.id}{#if app.assistant.open && app.assistant.storyId === story.id && !app.assistant.jumpingToSource}<StoryAssistantView {story} />{:else if app.agents.has(story.id)}<AgentView {story} />{:else}<StoryShell {story} />{/if}{/key}
{:else if app.loaded}
	<EmptyState title={t("stories.missing")} body={t("stories.missingBody")} />
{/if}
