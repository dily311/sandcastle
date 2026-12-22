<script lang="ts">
	import { useApp } from "$/app/state.svelte";
	import { t } from "$/i18n/index.svelte";
	import EmptyState from "$/ui/EmptyState.svelte";
	import StoryShelf from "$/ui/StoryShelf.svelte";

	const app = useApp();
</script>

{#if app.stories.length}
	<div><StoryShelf stories={app.stories} /></div>
{:else if app.loaded}
	<EmptyState title={t("stories.none")} />
{/if}

<style>
	div {
		padding: var(--space-5);
	}
</style>
