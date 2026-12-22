<script lang="ts">
	import { useApp } from "$/app/state.svelte";
	import { t } from "$/i18n/index.svelte";

	let { sha256 }: { sha256: string } = $props();
	const app = useApp();
	const url = $derived(app.pictures.url(sha256));
</script>

{#await url then found}
	{#if found}<img src={found} alt={t("story.picture")} draggable="false" />{:else}<span>{t("story.noPicture")}</span>{/if}
{/await}

<style>
	img {
		display: block;
	}
	span {
		color: var(--text-secondary);
		font-size: var(--fs-caption);
	}
</style>
