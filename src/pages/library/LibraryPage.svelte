<script lang="ts">
	import { useApp } from "$/app/state.svelte";
	import FilterChips from "$/ui/FilterChips.svelte";
	import { t } from "$/i18n/index.svelte";
	import Images from "./Images.svelte";
	import ItemList from "./ItemList.svelte";
	import Personas from "./Personas.svelte";

	/** Everything that shapes how stories are written and shown. */
	let { id }: { id: string | undefined } = $props();
	const { library, router } = useApp();
	const page = "library";
	const kinds = ["preset", "lorebook", "regex", "quick_reply", "sticker_pack", "status_panel", "story_card", "persona", "image"] as const;
	let picked = $state<(typeof kinds)[number]>("preset");
	const item = $derived(library.get(id));
	// Leaving an item goes back to others like it.
	$effect(() => {
		const kind = kinds.find(k => k === item?.kind);
		if (kind) picked = kind;
	});
</script>

{#snippet choose()}
	<FilterChips label={t("library.kinds")} value={picked} options={kinds.map(k => ({ value: k, label: t(`library.${k}`) }))} onchange={k => (picked = k)} />
	<p>{t(`library.${picked}Help`)}</p>
{/snippet}

<div class="page" class:open={item}>
	{#if picked === "image" && !item}
		<Images>{@render choose()}</Images>
	{:else if picked === "persona" && !item}
		<Personas>{@render choose()}</Personas>
	{:else}
		<ItemList kind={picked === "image" || picked === "persona" ? "preset" : picked} {id} onopen={made => router.go({ page, id: made.id })} onleave={() => router.up({ page })}>{@render choose()}</ItemList>
	{/if}
</div>

<style>
	.page {
		--field: var(--bg-sunken);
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
