<script lang="ts">
	import { useApp } from "$/app/state.svelte";
	import { t } from "$/i18n/index.svelte";

	/** A picture of a story or a room is only given to those who may see it there. */
	let { sha256, storyId = null, channel = null }: { sha256: string; storyId?: string | null; channel?: string | null } = $props();
	const app = useApp();
	const url = $derived((void app.personaEpoch, app.pictures.url(sha256, { storyId, channel })));
</script>

{#await url then found}
	{#if found}<img src={found} alt={t("story.picture")} draggable="false" />{:else}<span>{t("story.noPicture")}</span>{/if}
{/await}

<style>
	img {
		display: block;
	}
	span {
		color: var(--color-text-soft);
		font: var(--text-caption);
	}
</style>
