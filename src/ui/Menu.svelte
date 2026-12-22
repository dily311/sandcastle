<script lang="ts">
	import { tick } from "svelte";
	import IconButton from "./IconButton.svelte";
	import type { IconName } from "./icons";

	interface Item {
		label: string;
		danger?: boolean;
		/** Given for one choice out of several. */
		checked?: boolean;
		run: () => void;
	}
	let { label, items, icon = "more" }: { label: string; items: Item[]; icon?: IconName } = $props();
	let open = $state(false);
	let place = $state("");
	let button = $state<HTMLButtonElement>();
	let list = $state<HTMLDivElement>();

	async function show() {
		const box = button!.getBoundingClientRect();
		const right = `right: ${Math.max(8, window.innerWidth - box.right)}px; `;
		place = right + `top: ${box.bottom + 4}px`;
		open = true;
		await tick();
		// The top layer: neither a scrolling list nor a moving drawer shifts or clips it.
		list?.showPopover?.();
		if (list && list.getBoundingClientRect().bottom > window.innerHeight - 8) place = right + `bottom: ${window.innerHeight - box.top + 4}px`;
		(list?.querySelector<HTMLElement>("[aria-checked=true]") ?? list?.querySelector("button"))?.focus();
	}
	function hide(refocus = false) {
		open = false;
		if (refocus) button?.focus();
	}
	function onkeydown(e: KeyboardEvent) {
		const options = [...list!.querySelectorAll("button")];
		const at = options.indexOf(document.activeElement as HTMLButtonElement);
		const next = { ArrowDown: at + 1, ArrowUp: at - 1, Home: 0, End: -1 }[e.key];
		if (next !== undefined) options.at(next % options.length)?.focus();
		else if (e.key === "Escape") hide(true);
		else if (e.key === "Tab") return hide();
		else return;
		e.preventDefault();
		e.stopPropagation();
	}
</script>

<svelte:window
	onpointerdown={e => open && !list?.contains(e.target as Node) && !button?.contains(e.target as Node) && hide()}
	onresize={() => hide()}
	onscrollcapture={() => open && hide()}
/>

<IconButton {icon} {label} aria-haspopup="menu" aria-expanded={open} bind:element={button} onclick={() => (open ? hide() : show())} />
{#if open}
	<div class="menu" role="menu" popover="manual" tabindex="-1" aria-label={label} style={place} bind:this={list} {onkeydown}>
		{#each items as item (item.label)}
			<button
				type="button"
				role={item.checked === undefined ? "menuitem" : "menuitemradio"}
				aria-checked={item.checked}
				class:danger={item.danger}
				onclick={() => {
					hide(true);
					item.run();
				}}>{item.label}</button
			>
		{/each}
	</div>
{/if}

<style>
	.menu {
		position: fixed;
		inset: auto;
		margin: 0;
		border: 0;
		color: inherit;
		display: flex;
		flex-direction: column;
		min-width: 10rem;
		padding: var(--space-1);
		border-radius: var(--radius-sm);
		background: var(--bg-main);
		box-shadow: var(--shadow-popover);
	}
	button {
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
	@media (pointer: coarse) {
		button {
			min-height: var(--touch-target);
		}
	}
</style>
