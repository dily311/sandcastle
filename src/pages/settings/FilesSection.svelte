<script lang="ts">
	import Back from "$/app/Back.svelte";
	import type { SettingsTab } from "$/app/router.svelte";
	import { useApp } from "$/app/state.svelte";
	import { t } from "$/i18n/index.svelte";
	import type { LibraryKindV1 as Kind } from "$/lib/bindings";
	import ItemList from "$/pages/library/ItemList.svelte";
	import Select from "$/ui/Select.svelte";
	import Group from "./Group.svelte";
	import Row from "./Row.svelte";

	/** A section that is a list of files, and the file that is open. */
	let { tab, kind, item }: { tab: SettingsTab; kind: Kind; item?: string } = $props();
	const app = useApp();
	const { router } = app;
	const places = ["none", "sticker", "top", "inline"] as const;
	const list = $derived({ page: "settings", tab } as const);
</script>

{#snippet place()}
	{#if app.settings}
		<div class="place"><Group><Row label={t("status.place")} help={t(`status.place.${app.settings.statusPlace}Help`)}><Select label={t("status.place")} value={app.settings.statusPlace} options={places.map(value => ({ value, label: t(`status.place.${value}`) }))} onchange={statusPlace => app.change({ statusPlace })} /></Row></Group></div>
	{/if}
{/snippet}
<ItemList {kind} id={item} onopen={i => router.go({ ...list, item: i.id })} onleave={() => router.up(list)} head={tab === "status" ? place : undefined}>
	{#snippet title()}<Back /><h2>{t(`settings.${tab}`)}</h2>{/snippet}
</ItemList>

<style>
	.place {
		padding: var(--space-8) 0;
	}
	h2 {
		font: var(--text-body-strong);
	}
</style>
