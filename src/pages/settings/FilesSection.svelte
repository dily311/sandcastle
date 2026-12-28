<script lang="ts">
	import Back from "$/app/Back.svelte";
	import type { SettingsTab } from "$/app/router.svelte";
	import { useApp } from "$/app/state.svelte";
	import { t } from "$/i18n/index.svelte";
	import type { LibraryKindV1 as Kind } from "$/lib/bindings";
	import ItemList from "$/pages/library/ItemList.svelte";

	/** A section that is a list of files, and the file that is open. */
	let { tab, kind, item }: { tab: SettingsTab; kind: Kind; item?: string } = $props();
	const { router } = useApp();
	const list = $derived({ page: "settings", tab } as const);
</script>

<ItemList {kind} id={item} onopen={i => router.go({ ...list, item: i.id })} onleave={() => router.up(list)}>
	{#snippet title()}<Back /><h2>{t(`settings.${tab}`)}</h2>{/snippet}
</ItemList>

<style>
	h2 {
		padding: 0 var(--space-4);
		font: var(--text-body-strong);
	}
	/* Without the button before it, the name begins where the list does. */
	h2:first-child {
		padding-left: var(--bleed-icon);
	}
</style>
