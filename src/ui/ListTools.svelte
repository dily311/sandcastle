<script lang="ts">
	import { tick, type Snippet } from "svelte";
	import type { createShape } from "$/app/shape.svelte";
	import { t } from "$/i18n/index.svelte";
	import IconButton from "./IconButton.svelte";
	import OptionsPanel, { type Setting } from "./OptionsPanel.svelte";
	import SearchField from "./SearchField.svelte";

	interface Props {
		/** What the search field is called. Without it there is none. */
		search?: string;
		query?: string;
		shape?: ReturnType<typeof createShape>;
		settings?: Setting[];
		/** Something is left out of the list, or it is not in its first order. */
		changed?: boolean;
		onreset?: () => void;
		onpick?: () => void;
		title?: Snippet;
		/** What adds something new. */
		end?: Snippet;
		/** Stands in for the line while several things are picked. */
		picking?: Snippet;
		keepSearchWhilePicking?: boolean;
	}
	let { search, query = $bindable(""), shape, settings = [], changed = false, onreset, onpick, title, end, picking, keepSearchWhilePicking = false }: Props = $props();
	let wanted = $state(false);
	/** Never closed over words that still narrow the list. */
	const open = $derived(wanted || !!query);
	let bar = $state<HTMLElement>();
	async function toggle() {
		[wanted, query] = [!open, ""];
		await tick();
		if (wanted) bar?.querySelector<HTMLElement>(".find input")?.focus();
	}
	const other = $derived(shape?.now.layout === "cards" ? ({ icon: "menu", label: "shape.list" } as const) : ({ icon: "grid", label: "shape.cards" } as const));
	const all = $derived([...settings, ...(shape?.settings ?? [])]);
</script>

<!-- svelte-ignore a11y_no_static_element_interactions -->
<div
	class="bar"
	bind:this={bar}
	onkeydown={e => {
		if (e.key !== "Escape" || !open || !(e.target as Element).closest(".find")) return;
		e.stopPropagation();
		void toggle();
	}}
>
	<div class="line">
		{#if picking}{@render picking()}
		{:else}
			{@render title?.()}
			{#if shape}<IconButton icon={other.icon} label={t(other.label)} onclick={shape.flip} />{/if}
			<div class="end">
				{#if search}<IconButton icon="search" label={search} aria-expanded={open} onclick={toggle} />{/if}
				{#if onpick}<IconButton icon="checks" label={t("shape.pickMany")} onclick={onpick} />{/if}
				{#if all.length}<span class="options" class:changed><OptionsPanel icon="manage" label={t("shape.options")} settings={all} {onreset} /></span>{/if}
				{@render end?.()}
			</div>
		{/if}
	</div>
	{#if open && search && (!picking || keepSearchWhilePicking)}<div class="find"><SearchField label={search} bind:value={query} /></div>{/if}
</div>

<style>
	.bar {
		position: sticky;
		z-index: var(--layer-bar);
		top: 0;
		display: flex;
		flex: none;
		flex-direction: column;
		gap: var(--space-4);
		padding: var(--space-4) 0 var(--space-8);
		background-color: var(--color-background);
		/* Hides the edges of the cards that pass below. */
		box-shadow: 0 0 0 var(--stroke-thick) var(--color-background);
	}
	/* What the icons show ends where the cards end. */
	.line {
		display: flex;
		align-items: center;
		gap: var(--space-4);
		min-height: var(--height-control);
		margin: 0 calc(-1 * var(--bleed-icon));
	}
	.end {
		display: flex;
		align-items: center;
		gap: var(--space-4);
		margin-left: auto;
	}
	.line :global(button[aria-expanded="true"]) {
		background-color: var(--color-selected);
	}
	.options {
		position: relative;
		display: inline-flex;
	}
	.changed::after {
		position: absolute;
		top: var(--space-4);
		right: var(--space-4);
		width: var(--space-6);
		height: var(--space-6);
		border-radius: var(--radius-round);
		background-color: var(--color-text);
		content: "";
		pointer-events: none;
	}
	.find {
		display: flex;
	}
</style>
