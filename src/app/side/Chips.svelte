<script lang="ts">
	import { t } from "$/i18n/index.svelte";
	import Icon from "$/ui/Icon.svelte";
	import type { Snippet } from "svelte";
	import type { PersonRecordV1_Serialize as Person } from "$/lib/bindings";
	import Thumb from "$/ui/Thumb.svelte";
	import Menu, { type MenuItem } from "$/ui/Menu.svelte";

	interface Entry {
		id: string;
		label: string;
		person?: Person;
	}
	/** What is attached, as chips. The rest is one menu away. */
	let { label, picked, onremove, onopen, more, add }: { label: string; picked: Entry[]; onremove: (id: string) => void; onopen: (id: string) => void; more?: MenuItem[]; add?: Snippet } = $props();
</script>

<div role="group" aria-label={label}>
	{#each picked as entry (entry.id)}
		<span class="chip"><button type="button" class="name" title={t("side.edit", { name: entry.label })} onclick={() => onopen(entry.id)}>{#if entry.person}<Thumb person={entry.person} size="1.25rem" />{/if}<span>{entry.label}</span></button><button type="button" aria-label={t("side.detach", { name: entry.label })} onclick={() => onremove(entry.id)}><Icon name="close" small /></button></span>
	{:else}
		<span class="none">{t("side.none")}</span>
	{/each}
	{#if add}{@render add()}{:else if more}<Menu icon="plus" label={t("side.attach", { name: label })} items={more} />{/if}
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
		display: flex;
		align-items: center;
		gap: 0.375rem;
		width: auto;
		min-width: 0;
		padding-left: var(--space-2);
		font-weight: var(--fw-medium);
	}
	.name span {
		overflow: hidden;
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
