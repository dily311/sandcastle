<script lang="ts">
	import { useApp } from "$/app/state.svelte";
	import { t } from "$/i18n/index.svelte";
	import { viewer, type Shown } from "./viewing.svelte";

	/** With `among`, a press shows it large, and the others there come before and after it. `small` is for tiles. */
	let { sha256, small = false, among }: { sha256: string; small?: boolean; among?: Shown[] } = $props();
	const app = useApp();
	const url = $derived(small ? app.pictures.small(sha256) : app.pictures.url(sha256));
	const at = $derived(Math.max(0, among?.findIndex(one => one.sha256 === sha256) ?? 0));
</script>

{#snippet image()}
	{#await url then found}
		{#if found}<img src={found} alt={t("story.picture")} draggable="false" />{:else}<span>{t("story.noPicture")}</span>{/if}
	{/await}
{/snippet}
{#if among}
	<button type="button" aria-label={t("pictures.open", { name: among[at]?.name || t("story.picture") })} onclick={() => viewer.show(among, at)}>{@render image()}</button>
{:else}{@render image()}{/if}

<style>
	img {
		display: block;
	}
	button {
		display: block;
		max-width: 100%;
		padding: 0;
		border: 0;
		border-radius: var(--radius-sm);
		background: transparent;
		cursor: zoom-in;
	}
	span {
		color: var(--text-secondary);
		font-size: var(--fs-caption);
	}
</style>
