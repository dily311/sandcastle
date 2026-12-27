<script lang="ts">
	import { t } from "$/i18n/index.svelte";
	import Icon from "$/ui/Icon.svelte";
	import type { Snippet } from "svelte";
	import type { PersonRecordV1_Serialize as Person } from "$/lib/bindings";
	import Face from "$/ui/Face.svelte";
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
		<span class="chip"><button type="button" class="name" title={t("side.edit", { name: entry.label })} onclick={() => onopen(entry.id)}>{#if entry.person}<Face person={entry.person} size="1.25rem" />{/if}<span>{entry.label}</span></button><button type="button" aria-label={t("side.detach", { name: entry.label })} onclick={() => onremove(entry.id)}><Icon name="close" small /></button></span>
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
		gap: var(--space-4);
		min-height: var(--height-property);
		padding: var(--space-2);
		border-radius: var(--radius-control);
		background-color: var(--color-card);
		--color-input: var(--color-input-card);
	}
	.chip {
		display: inline-flex;
		align-items: center;
		max-width: 100%;
		border-radius: var(--radius-small);
		background: var(--color-scope-global);
		color: var(--color-on-scope-global);
		font: var(--text-caption);
	}
	.chip button {
		display: grid;
		place-items: center;
		width: 1.75rem;
		height: var(--height-pill);
		padding: 0;
		border: 0;
		background: transparent;
	}
	.chip .name {
		display: flex;
		align-items: center;
		gap: var(--space-6);
		width: auto;
		min-width: 0;
		padding-left: var(--space-8);
		font-weight: var(--weight-medium);
	}
	.name span {
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
	}
	.none {
		padding-left: var(--space-8);
		color: var(--color-text-soft);
		font: var(--text-body);
	}
	div > :global(button:last-of-type) {
		margin-left: auto;
	}
</style>
