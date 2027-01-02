<script lang="ts">
	import { t } from "$/i18n/index.svelte";
	import appIcon from "../../src-tauri/icons/sand_shovel_icon.svg";
	import IconButton from "$/ui/IconButton.svelte";
	import { useApp } from "./state.svelte";

	/** The same buttons at the same place, whether the sidebar is open or not. */
	let { open, toggle }: { open: boolean; toggle: () => void } = $props();
	const app = useApp();
	const { router, layout } = app;
</script>

<button type="button" class="sc-press" aria-label={t("settings.title")} title={t("settings.title")} onclick={() => router.go({ page: "settings", tab: layout.narrow ? undefined : router.lastSettings })}>
	<img src={appIcon} alt="" draggable="false" />
</button>
<IconButton icon="left" label={t(open ? "side.leftClose" : "side.leftOpen")} aria-expanded={open} onclick={toggle} />
{#if open || !layout.narrow}
	<IconButton icon="search" label={t("search.title")} onclick={() => app.search()} />
{/if}
<!-- A phone goes back with its own button. -->
{#if !layout.narrow}
	<IconButton icon="arrowLeft" label={t("nav.previous")} disabled={!router.canBack} onclick={router.back} />
	<IconButton icon="arrowRight" label={t("nav.next")} disabled={!router.canForward} onclick={router.forward} />
{/if}

<style>
	button {
		display: inline-grid;
		flex: none;
		place-items: center;
		width: var(--height-control);
		height: var(--height-control);
		border-radius: var(--radius-control);
	}
	img {
		width: var(--size-icon-large);
		height: var(--size-icon-large);
	}
</style>
