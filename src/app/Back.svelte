<script lang="ts">
	import { t } from "$/i18n/index.svelte";
	import IconButton from "$/ui/IconButton.svelte";
	import { parentOf } from "./router.svelte";
	import { useApp } from "./state.svelte";

	/** To the page above. On a phone the top of the window has this button. */
	const { router, layout } = useApp();
	const above = $derived(layout.narrow ? null : parentOf(router.route));
</script>

{#if above}<IconButton icon="back" label={t("nav.back")} onclick={() => router.up(above)} />{/if}
