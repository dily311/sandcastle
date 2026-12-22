<script lang="ts">
	import type { StoryRecordV1_Serialize as Story } from "$/lib/bindings";
	import { useApp } from "$/app/state.svelte";
	import { t } from "$/i18n/index.svelte";
	import EmptyState from "$/ui/EmptyState.svelte";

	let { story }: { story: Story | undefined } = $props();
	const app = useApp();
</script>

{#if story}
	<EmptyState title={t("soon.title")} body={t("soon.body")} />
{:else if app.loaded}
	<EmptyState title={t("stories.missing")} body={t("stories.missingBody")} />
{/if}
