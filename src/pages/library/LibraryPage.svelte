<script lang="ts">
	import { useApp } from "$/app/state.svelte";
	import Filters from "$/app/side/Filters.svelte";
	import { t } from "$/i18n/index.svelte";
	import Images from "./Images.svelte";
	import ItemList from "./ItemList.svelte";

	/** Everything that shapes how stories are written and shown. `lore` shows lorebooks alone. */
	let { lore = false, id }: { lore?: boolean; id: string | undefined } = $props();
	const { library, router } = useApp();
	const kinds = ["preset", "regex", "sticker_pack", "status_panel", "story_card", "image"] as const;
	const page = $derived(lore ? ("world" as const) : ("library" as const));
	let picked = $state<(typeof kinds)[number]>("preset");
</script>

{#snippet choose()}
	{#if !lore}<Filters label={t("library.kinds")} value={picked} options={kinds.map(k => ({ value: k, label: t(`library.${k}`) }))} onchange={k => (picked = k)} /><p>{t(`library.${picked}Help`)}</p>{/if}
{/snippet}

<div class="page" class:open={library.get(id)}>
	{#if picked === "image" && !lore && !id}
		{@render choose()}
		<Images />
	{:else}
		<ItemList kind={lore ? "lorebook" : picked === "image" ? "preset" : picked} {id} onopen={item => router.go({ page, id: item.id })} onleave={() => router.up({ page })}>{@render choose()}</ItemList>
	{/if}
</div>

<style>
	.page {
		display: flex;
		flex: 1;
		flex-direction: column;
		gap: var(--space-3);
		width: 100%;
		max-width: 50rem;
		margin: 0 auto;
		padding: var(--space-2) var(--space-5) var(--space-8);
	}
	.open {
		max-width: 46.5rem;
	}
	p {
		color: var(--text-secondary);
		font-size: var(--fs-secondary);
	}
</style>
