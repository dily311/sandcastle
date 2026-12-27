<script lang="ts">
	import type { PersonRecordV1_Serialize as Person } from "$/lib/bindings";
	import { t } from "$/i18n/index.svelte";
	import Button from "$/ui/Button.svelte";
	import Dialog from "$/ui/Dialog.svelte";
	import RadioGroup from "$/ui/RadioGroup.svelte";
	import SearchField from "$/ui/SearchField.svelte";
	import type { Memory } from "./memories";
	import MemorySpace from "./MemorySpace.svelte";
	import RelationMap from "./RelationMap.svelte";
	import { relationsOf } from "./relations";

	/** Loaded when it is asked for, and gone with its drawing when it closes. */
	let { memories, used, people, onshow, onclose }: { memories: Memory[]; used: Set<string>; people: Person[]; onshow: (memory: Memory) => void; onclose: () => void } = $props();
	/** Comparing every pair takes longer the more there are. */
	const MOST = 600;
	const drawn = $derived(memories.slice(0, MOST));
	let view = $state<"space" | "people">("space");
	let query = $state("");
	let selected = $state<string | null>(null);
	const words = $derived(query.trim().toLocaleLowerCase());
	const shown = $derived(words ? new Set(drawn.filter(m => `${m.title} ${m.text} ${m.detail}`.toLocaleLowerCase().includes(words)).map(m => m.id)) : null);
	const memory = $derived(drawn.find(m => m.id === selected));
	const relations = $derived(relationsOf(people, memories));
</script>

<Dialog title={t("space.title")} full {onclose}>
	<div class="top">
		<RadioGroup label={t("space.title")} value={view} options={(["space", "people"] as const).map(value => ({ value, label: t(`space.view.${value}`) }))} onchange={next => (view = next)} />
		{#if view === "space"}<SearchField label={t("space.search")} bind:value={query} />{/if}
	</div>
	{#if view === "people"}<RelationMap {people} {relations} />
	{:else}
		<MemorySpace memories={drawn} {used} {selected} {shown} onpick={id => (selected = id)} />
		{#if memory}
			<div class="card" role="status">
				<p>{#if memory.title}<b>{memory.title}</b> {/if}{memory.text}</p>
				{#if memory.detail && memory.detail !== memory.text}<small>{memory.detail}</small>{/if}
				{#if BigInt(memory.seq) > 0n}<Button onclick={() => onshow(memory)}>{t("moment.open")}</Button>{/if}
			</div>
		{:else}<p class="note">{t("space.help")}{#if memories.length > MOST} {t("space.most", { count: String(MOST) })}{/if}</p>{/if}
	{/if}
</Dialog>

<style>
	.top {
		display: flex;
		flex-wrap: wrap;
		gap: var(--space-8);
	}
	.card {
		display: flex;
		flex-direction: column;
		align-items: flex-start;
		gap: var(--space-8);
		padding: var(--space-12);
		border-radius: var(--radius-card);
		background-color: var(--color-sunken);
	}
	b {
		font: var(--text-body-strong);
	}
	small,
	.note {
		color: var(--color-text-soft);
		font: var(--text-caption);
	}
</style>
