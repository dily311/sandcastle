<script lang="ts">
	import type { IconName } from "./icons";
	import Popover from "./Popover.svelte";

	interface Item {
		label: string;
		danger?: boolean;
		/** Given for one choice out of several. */
		checked?: boolean;
		run: () => void;
	}
	let { label, items, icon = "more" }: { label: string; items: Item[]; icon?: IconName } = $props();

	function onkeydown(e: KeyboardEvent, panel: HTMLElement) {
		const options = [...panel.querySelectorAll("button")];
		const at = options.indexOf(document.activeElement as HTMLButtonElement);
		const next = { ArrowDown: at + 1, ArrowUp: at - 1, Home: 0, End: -1 }[e.key];
		if (next === undefined) return;
		e.preventDefault();
		options.at(next % options.length)?.focus();
	}
</script>

<Popover {label} {icon} role="menu" {onkeydown}>
	{#snippet children(close)}
		{#each items as item, i (i)}
			<button
				type="button"
				role={item.checked === undefined ? "menuitem" : "menuitemradio"}
				aria-checked={item.checked}
				class:danger={item.danger}
				onclick={() => {
					close();
					item.run();
				}}>{item.label}</button
			>
		{/each}
	{/snippet}
</Popover>

<style>
	button {
		display: block;
		width: 100%;
		min-height: 2.25rem;
		padding: 0 var(--space-3);
		border: 0;
		border-radius: var(--radius-sm);
		background: transparent;
		font-size: var(--fs-secondary);
		text-align: left;
	}
	button:hover,
	button:focus-visible {
		background: var(--bg-hover);
	}
	[aria-checked="true"] {
		background: var(--bg-active);
		font-weight: var(--fw-bold);
	}
	.danger {
		color: var(--danger);
	}
</style>
