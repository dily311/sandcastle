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
	import { t } from "$/i18n/index.svelte";
	import Face from "./Face.svelte";
	import Icon from "./Icon.svelte";
	import Popover from "./Popover.svelte";

	/** A select whose list can be searched. */
	let { label, value, options, onchange }: { label: string; value: string; options: Choice[]; onchange: (value: string) => void } = $props();
	const current = $derived(options.find(o => o.value === value));
	let query = $state("");
	const words = $derived(query.trim().toLocaleLowerCase());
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
		<span class="now">{current?.label ?? t("side.none")}</span>
	{/snippet}
	{#snippet children(close)}
		<label class="search"><Icon name="search" small /><input type="search" data-first aria-label={t("common.search")} placeholder={t("common.search")} autocomplete="off" bind:value={query} /></label>
		<div role="listbox" aria-label={label}>
			{#each found as option (option.value)}
				<button
					type="button"
					role="option"
					aria-selected={option.value === value}
					onclick={() => {
						close();
						if (option.value !== value) onchange(option.value);
					}}
				>
					{#if option.person}<Face person={option.person} size="1.75rem" />{/if}
					<span class="text"><span>{option.label}</span>{#if option.detail}<small>{option.detail}</small>{/if}</span>
					{#if option.value === value}<Icon name="check" small />{/if}
				</button>
			{:else}
				<p>{t("common.noMatch")}</p>
			{/each}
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
		z-index: 1;
		top: 0;
		display: flex;
		align-items: center;
		gap: var(--space-2);
		height: 2.25rem;
		padding: 0 var(--space-2);
		border-radius: var(--radius-sm);
		background: var(--bg-sunken);
		color: var(--text-secondary);
	}
	.search input {
		flex: 1;
		min-width: 0;
		padding: 0;
		border: 0;
		outline: 0;
		background: transparent;
		color: var(--text-primary);
		font-size: var(--fs-secondary);
	}
	[role="listbox"] {
		padding-top: 0.25rem;
	}
	[role="option"] {
		display: flex;
		align-items: center;
		gap: var(--space-2);
		width: 100%;
		min-height: 2.25rem;
		padding: 0.25rem var(--space-2);
		border: 0;
		border-radius: var(--radius-sm);
		background: transparent;
		font-size: var(--fs-secondary);
		text-align: left;
	}
	[role="option"]:hover,
	[role="option"]:focus-visible {
		background: var(--bg-hover);
	}
	[aria-selected="true"] {
		background: var(--bg-active);
		font-weight: var(--fw-bold);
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
		color: var(--text-secondary);
		font-size: var(--fs-caption);
		font-weight: var(--fw-regular);
	}
	p {
		padding: var(--space-2);
	}
</style>
