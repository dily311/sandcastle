<script lang="ts" module>
	import type { PersonRecordV1_Serialize as Person } from "$/lib/bindings";

	export interface Choice {
		value: string;
		label: string;
		detail?: string;
		person?: Person;
	}
</script>

<script lang="ts">
	import type { Snippet } from "svelte";
	import { t } from "$/i18n/index.svelte";
	import Face from "./Face.svelte";
	import Icon from "./Icon.svelte";
	import Popover from "./Popover.svelte";

	/** A select whose list can be searched. */
	let { label, value, options, lead, onchange }: { label: string; value: string; options: Choice[]; /** A small picture before each name. */ lead?: Snippet<[string]>; onchange: (value: string) => void } = $props();
	const current = $derived(options.find(o => o.value === value));
	let query = $state("");
	const words = $derived(query.trim().toLocaleLowerCase());
	/** Typing narrows a long list down. */
	const SHOWN = 100;
	const found = $derived(options.filter(o => `${o.label} ${o.detail ?? ""}`.toLocaleLowerCase().includes(words)));

	function onkeydown(e: KeyboardEvent, panel: HTMLElement) {
		const rows = [...panel.querySelectorAll<HTMLElement>("[role=option]")];
		if (e.key === "Enter" && e.target instanceof HTMLInputElement && !e.isComposing) {
			e.preventDefault();
			rows[0]?.click();
		}
		const at = rows.indexOf(document.activeElement as HTMLElement);
		const next = { ArrowDown: at + 1, ArrowUp: at - 1 }[e.key];
		if (next === undefined || !rows.length) return;
		e.preventDefault();
		rows.at(next % rows.length)?.focus();
	}
</script>

<Popover label="{label}: {current?.label ?? t('side.none')}" icon="down" role="dialog" changes {onkeydown} onopen={() => (query = "")}>
	{#snippet button()}
		{#if current?.person}<Face person={current.person} size="1.375rem" />{/if}
		{@render lead?.(value)}
		<span class="now">{current?.label ?? t("side.none")}</span>
	{/snippet}
	{#snippet children(close)}
		<label class="search sc-field"><Icon name="search" small /><input type="search" data-first aria-label={t("common.search")} placeholder={t("common.search")} autocomplete="off" bind:value={query} /></label>
		<div role="listbox" aria-label={label}>
			{#each found.slice(0, SHOWN) as option (option.value)}
				<button
					type="button"
					class="sc-press sc-press-inset"
					role="option"
					aria-selected={option.value === value}
					onclick={() => {
						close();
						if (option.value !== value) onchange(option.value);
					}}
				>
					{#if option.person}<Face person={option.person} size="1.75rem" />{/if}
					{@render lead?.(option.value)}
					<span class="text"><span>{option.label}</span>{#if option.detail}<small>{option.detail}</small>{/if}</span>
					{#if option.value === value}<Icon name="check" small />{/if}
				</button>
			{:else}
				<p>{t("common.noMatch")}</p>
			{/each}
			{#if found.length > SHOWN}<p>{t("common.more", { count: String(found.length - SHOWN) })}</p>{/if}
		</div>
	{/snippet}
</Popover>

<style>
	.now {
		flex: 1;
		min-width: 0;
		overflow: hidden;
		text-align: left;
		text-overflow: ellipsis;
		white-space: nowrap;
	}
	.search {
		position: sticky;
		z-index: var(--layer-content);
		top: 0;
		display: flex;
		align-items: center;
		gap: var(--space-8);
		min-height: var(--height-control);
		padding: 0 var(--space-10);
		border-radius: var(--radius-control);
		background-color: var(--color-input);
		color: var(--color-text-faint);
	}
	.search input {
		flex: 1;
		min-width: 0;
		outline: 0;
		color: var(--color-text);
	}
	[role="listbox"] {
		padding-top: var(--space-4);
	}
	[role="option"] {
		display: flex;
		align-items: center;
		gap: var(--space-8);
		width: 100%;
		min-height: var(--height-row);
		padding: 0 var(--space-8);
		border-radius: var(--radius-control);
		padding-block: var(--space-4);
	}
	[aria-selected="true"] {
		font: var(--text-body-medium);
	}
	.text {
		display: flex;
		flex: 1;
		flex-direction: column;
		min-width: 0;
		overflow-wrap: anywhere;
	}
	small,
	p {
		color: var(--color-text-soft);
		font: var(--text-caption);
	}
	p {
		padding: var(--space-8);
	}
</style>
