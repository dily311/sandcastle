<script lang="ts">
	import { t } from "$/i18n/index.svelte";
	import Icon from "$/ui/Icon.svelte";
	import Menu from "$/ui/Menu.svelte";

	interface Entry {
		id: string;
		label: string;
	}
	/** What is attached, as chips. The rest is one menu away. */
	let { label, picked, others, onadd, onremove, onimport }: { label: string; picked: Entry[]; others: Entry[]; onadd: (id: string) => void; onremove: (id: string) => void; onimport: () => void } = $props();
</script>

<div role="group" aria-label={label}>
	{#each picked as entry (entry.id)}
		<span class="chip"><span>{entry.label}</span><button type="button" aria-label={t("side.detach", { name: entry.label })} onclick={() => onremove(entry.id)}><Icon name="close" small /></button></span>
	{:else}
		<span class="none">{t("side.none")}</span>
	{/each}
	<Menu icon="plus" label={t("side.attach", { name: label })} items={[...others.map(o => ({ label: o.label, run: () => onadd(o.id) })), { label: t("side.fromFile"), run: onimport }]} />
</div>

<style>
	div {
		display: flex;
		flex-wrap: wrap;
		align-items: center;
		gap: 0.25rem;
		min-height: 2.25rem;
		padding: 0.125rem;
		border-radius: var(--radius-sm);
		background: var(--bg-main);
	}
	.chip {
		display: inline-flex;
		align-items: center;
		max-width: 100%;
		border-radius: 0.375rem;
		background: var(--accent-soft);
		font-size: var(--fs-secondary);
	}
	.chip span {
		min-width: 0;
		overflow: hidden;
		padding-left: var(--space-2);
		text-overflow: ellipsis;
		white-space: nowrap;
	}
	.chip button {
		display: grid;
		place-items: center;
		width: 1.75rem;
		height: 1.75rem;
		padding: 0;
		border: 0;
		background: transparent;
	}
	.none {
		padding-left: var(--space-2);
		color: var(--text-secondary);
		font-size: var(--fs-secondary);
	}
	div > :global(button:last-of-type) {
		margin-left: auto;
	}
</style>
