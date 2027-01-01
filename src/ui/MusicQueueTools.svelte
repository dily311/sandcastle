<script lang="ts">
	import { t } from "$/i18n/index.svelte";
	import IconButton from "./IconButton.svelte";
	import Menu, { type MenuItem } from "./Menu.svelte";
	import SearchField from "./SearchField.svelte";
	import Select from "./Select.svelte";
	let { chosen, choices, query = $bindable(null), orders, onchoose, disabled = false }: {
		chosen: string; choices: { value: string; label: string }[]; query: string | null; orders: MenuItem[];
		onchoose: (id: string) => unknown; disabled?: boolean;
	} = $props();
	function endSearch(e: KeyboardEvent) {
		if (e.key !== "Escape" || e.isComposing) return;
		e.preventDefault();
		e.stopPropagation();
		query = null;
	}
	const focus = (element: HTMLElement) => element.querySelector("input")?.focus();
</script>
<div class="list">
	<Select label={t("music.queue")} value={chosen} options={choices} onchange={onchoose} {disabled} />
	<IconButton icon="search" label={t("music.queueSearch")} aria-expanded={query !== null} {disabled} onclick={() => query = query === null ? "" : null} />
	<Menu icon="sort" label={t("music.order")} items={orders} />
</div>
{#if query !== null}<div class="find" role="presentation" {@attach focus} onkeydown={endSearch}><SearchField label={t("music.queueSearch")} bind:value={query} /></div>{/if}
<style>
	.list {
		display: flex;
		align-items: center;
		gap: var(--space-2);
	}
	.list > :global(div:first-child) { flex: 1; min-width: 0; }
	.list > :global(button[aria-expanded="true"]) {
		--press-selected: transparent;
		--press-selected-ink: var(--color-text);
	}
	.find { display: flex; }
</style>
