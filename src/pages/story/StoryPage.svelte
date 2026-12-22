<script lang="ts">
	import type { StoryRecordV1_Serialize as Story } from "$/lib/bindings";
	import { useApp } from "$/app/state.svelte";
	import { t } from "$/i18n/index.svelte";
	import EmptyState from "$/ui/EmptyState.svelte";
	import StoryView from "./StoryView.svelte";

	let { story }: { story: Story | undefined } = $props();
	const app = useApp();
</script>

{#if story}
	{#key story.id}<StoryView {story} />{/key}
{:else if app.loaded}
	<EmptyState title={t("stories.missing")} body={t("stories.missingBody")} />
{/if}
