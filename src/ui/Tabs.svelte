<script lang="ts" generics="T extends string">
	import type { Snippet } from "svelte";
	import Icon from "./Icon.svelte";
	import type { IconName } from "./icons";

	/** Changes what the page is about. Only the chosen one has a line below it. */
	let { label, tabs, value, onchange, afterTab }: { label: string; tabs: { value: T; label: string; icon: IconName }[]; value: T; onchange: (value: T) => void; afterTab?: Snippet<[T]> } = $props();
	let row = $state<HTMLElement>();
	function onkeydown(e: KeyboardEvent) {
		if (!(e.target instanceof HTMLElement) || e.target.getAttribute("role") !== "tab") return;
		const at = [...(row?.querySelectorAll("[role=tab]") ?? [])].indexOf(e.target);
		const next = { ArrowRight: at + 1, ArrowLeft: at - 1, Home: 0, End: -1 }[e.key];
		if (at < 0 || next === undefined) return;
		e.preventDefault();
		const to = (next + tabs.length) % tabs.length;
		onchange(tabs[to].value);
		row?.querySelectorAll<HTMLElement>("[role=tab]")[to]?.focus();
	}
</script>

<div role="tablist" tabindex="-1" aria-label={label} bind:this={row} {onkeydown}>
	{#each tabs as tab (tab.value)}
		<button type="button" class="sc-press sc-press-inset sc-tab" role="tab" aria-selected={tab.value === value} tabindex={tab.value === value || (!tabs.some(one => one.value === value) && tab === tabs[0]) ? 0 : -1} onclick={() => onchange(tab.value)}><Icon name={tab.icon} />{tab.label}</button>
		{#if afterTab}{@render afterTab(tab.value)}{/if}
	{/each}
</div>

<style>
	div {
		position: relative;
		display: flex;
		flex: none;
		min-width: 0;
		align-items: center;
		height: var(--height-bar);
		margin: 0 calc(-1 * var(--space-12));
		overflow-x: auto;
		scrollbar-width: none;
	}
	button {
		--press-ink: var(--color-text-soft);
		display: flex;
		flex: none;
		align-items: center;
		align-self: center;
		gap: var(--space-6);
		height: var(--height-control);
		padding: 0 var(--space-12);
		border-radius: var(--radius-control);
		white-space: nowrap;
	}
	[aria-selected="true"] {
		font: var(--text-body-strong);
	}
</style>
