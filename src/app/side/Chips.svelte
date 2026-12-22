<script lang="ts">
	import { t } from "$/i18n/index.svelte";
	import Icon from "$/ui/Icon.svelte";
	import Menu from "$/ui/Menu.svelte";

	interface Entry {
		id: string;
		label: string;
	}
	/** What is attached, as chips. The rest is one menu away. */
	let { label, picked, others, onadd, onremove, onimport, onopen, onnew }: { label: string; picked: Entry[]; others: Entry[]; onadd: (id: string) => void; onremove: (id: string) => void; onimport: () => void; onopen: (id: string) => void; onnew?: () => void } = $props();
</script>

<div role="group" aria-label={label}>
	{#each picked as entry (entry.id)}
		<span class="chip"><button type="button" class="name" title={t("side.edit", { name: entry.label })} onclick={() => onopen(entry.id)}>{entry.label}</button><button type="button" aria-label={t("side.detach", { name: entry.label })} onclick={() => onremove(entry.id)}><Icon name="close" small /></button></span>
	{:else}
		<span class="none">{t("side.none")}</span>
	{/each}
	<Menu icon="plus" label={t("side.attach", { name: label })} items={[...others.map(o => ({ label: o.label, run: () => onadd(o.id) })), ...(onnew ? [{ label: t("library.new.lorebook"), run: onnew }] : []), { label: t("side.fromFile"), run: onimport }]} />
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
		background: var(--bg-active);
		font-size: var(--fs-caption);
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
	.chip .name {
		display: block;
		width: auto;
		min-width: 0;
		overflow: hidden;
		padding-left: var(--space-2);
		font-weight: var(--fw-medium);
		text-overflow: ellipsis;
		white-space: nowrap;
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
