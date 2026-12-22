<script lang="ts">
	import { useApp } from "$/app/state.svelte";
	import { t } from "$/i18n/index.svelte";
	import EmptyState from "$/ui/EmptyState.svelte";
	import StoryShelf from "$/ui/StoryShelf.svelte";

	const app = useApp();
</script>

{#if app.stories.length}
	<section>
		<h2>{t("home.continue")}</h2>
		<StoryShelf stories={app.stories.slice(0, 6)} />
	</section>
{:else if app.loaded}
	<EmptyState title={t("stories.none")} />
{/if}

<style>
	section {
		width: 100%;
		max-width: var(--narrative-max-width);
		margin: 0 auto;
		padding: var(--space-6) var(--space-5);
	}
	h2 {
		margin-bottom: var(--space-4);
		font-size: var(--fs-section-heading);
		font-weight: var(--fw-heavy);
	}
</style>
