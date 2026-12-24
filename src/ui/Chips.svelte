<script lang="ts" generics="T extends string">
	import { t } from "$/i18n/index.svelte";
	import Icon from "./Icon.svelte";

	/** What was picked out of many, each with a way to take it out again. */
	let { label, items, onremove }: { label: string; items: { value: T; label: string }[]; onremove: (value: T) => void } = $props();
</script>

<ul aria-label={label}>
	{#each items as item (item.value)}
		<li><span>{item.label}</span><button type="button" aria-label={t("chips.remove", { name: item.label })} title={t("chips.remove", { name: item.label })} onclick={() => onremove(item.value)}><Icon name="close" /></button></li>
	{/each}
</ul>

<style>
	ul {
		display: flex;
		flex-wrap: wrap;
		gap: var(--space-15);
		margin: 0;
		padding: 0;
		list-style: none;
	}
	li {
		display: inline-flex;
		align-items: center;
		max-width: 100%;
		height: var(--chip-height);
		padding-left: var(--space-2);
		border-radius: var(--radius-xs);
		background: var(--bg-hover);
		font-size: var(--fs-caption);
		font-weight: var(--fw-control);
	}
	span {
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
	}
	button {
		display: grid;
		flex-shrink: 0;
		place-items: center;
		width: 1.5rem;
		height: var(--chip-height);
		padding: 0;
		border: 0;
		border-radius: var(--radius-xs);
		background: transparent;
		color: var(--text-secondary);
		--icon-size: 0.75rem;
	}
	button:hover {
		color: var(--text-primary);
	}
</style>
