<script lang="ts">
	import { useApp } from "$/app/state.svelte";
	import Filters from "$/app/side/Filters.svelte";
	import { t } from "$/i18n/index.svelte";
	import Images from "./Images.svelte";
	import ItemList from "./ItemList.svelte";

	/** Everything that shapes how stories are written and shown. */
	let { id }: { id: string | undefined } = $props();
	const { library, router } = useApp();
	const page = "library";
	const kinds = ["preset", "lorebook", "regex", "quick_reply", "sticker_pack", "status_panel", "story_card", "image"] as const;
	let picked = $state<(typeof kinds)[number]>("preset");
	const item = $derived(library.get(id));
	// Leaving an item goes back to others like it.
	$effect(() => {
		const kind = kinds.find(k => k === item?.kind);
		if (kind) picked = kind;
	});
</script>

{#snippet choose()}
	<Filters label={t("library.kinds")} value={picked} options={kinds.map(k => ({ value: k, label: t(`library.${k}`) }))} onchange={k => (picked = k)} />
	<p>{t(`library.${picked}Help`)}</p>
{/snippet}

<div class="page" class:open={item}>
	{#if picked === "image" && !item}
		<Images>{@render choose()}</Images>
	{:else}
		<ItemList kind={picked === "image" ? "preset" : picked} {id} onopen={made => router.go({ page, id: made.id })} onleave={() => router.up({ page })}>{@render choose()}</ItemList>
	{/if}
</div>

<style>
	.page {
		display: flex;
		flex: 1;
		flex-direction: column;
		gap: var(--space-12);
		width: 100%;
		max-width: calc(var(--width-form) + var(--space-page) * 2);
		margin: 0 auto;
		padding: var(--space-8) var(--space-page) var(--space-32);
	}
	.open {
		max-width: calc(var(--width-form) + var(--space-page) * 2);
	}
	p {
		color: var(--color-text-soft);
		font: var(--text-body);
	}
</style>
