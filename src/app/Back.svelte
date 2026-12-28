<script lang="ts">
	import { t } from "$/i18n/index.svelte";
	import IconButton from "$/ui/IconButton.svelte";
	import { parentOf } from "./router.svelte";
	import { useApp } from "./state.svelte";

	/** To the page above. On a phone the top of the window has this button. */
	const { router, layout } = useApp();
	const above = $derived.by(() => {
		const parent = layout.narrow ? null : parentOf(router.route);
		// The list of settings already stands beside its sections.
		return parent?.page === "settings" && !parent.tab ? null : parent;
	});
</script>

{#if above}<IconButton icon="back" label={t("nav.back")} onclick={() => router.up(above)} />{/if}
