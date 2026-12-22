<script lang="ts">
	import { useApp } from "$/app/state.svelte";
	import { t } from "$/i18n/index.svelte";
	import ItemList from "$/pages/library/ItemList.svelte";
	import Section from "./Section.svelte";

	let { item }: { item?: string } = $props();
	const { library, router } = useApp();
	const list = { page: "settings", tab: "presets" } as const;
</script>

{#snippet items()}<ItemList kind="preset" id={item} onopen={i => router.go({ ...list, item: i.id })} onleave={() => router.up(list)} />{/snippet}
{#if library.get(item)}{@render items()}{:else}<Section title={t("settings.presets")} lead={t("settings.presetsLead")}>{@render items()}</Section>{/if}
