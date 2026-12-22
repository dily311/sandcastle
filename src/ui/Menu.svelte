<script lang="ts">
	import { tick } from "svelte";
	import IconButton from "./IconButton.svelte";
	import type { IconName } from "./icons";

	interface Item {
		/** Neighbours with the same section are set apart under its name. */
		section?: string;
		label: string;
		danger?: boolean;
		/** Given for one choice out of several. */
		checked?: boolean;
		run: () => void;
	}
	let { label, items, icon = "more" }: { label: string; items: Item[]; icon?: IconName } = $props();
	const sections = $derived.by(() => {
		const out: { name: string; items: Item[] }[] = [];
		for (const item of items) {
			const name = item.section ?? "";
			if (out.at(-1)?.name === name) out.at(-1)!.items.push(item);
			else out.push({ name, items: [item] });
		}
		return out;
	});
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
		const above = box.top - 12;
		const below = window.innerHeight - box.bottom - 12;
		if (list && list.scrollHeight > below && above > below) place = right + `bottom: ${window.innerHeight - box.top + 4}px; max-height: ${above}px`;
		else place += `; max-height: ${below}px`;
		await tick();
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
	onscrollcapture={e => open && e.target !== list && hide()}
/>

<IconButton {icon} {label} aria-haspopup="menu" aria-expanded={open} bind:element={button} onclick={() => (open ? hide() : show())} />
{#if open}
	<div class="menu" role="menu" popover="manual" tabindex="-1" aria-label={label} style={place} bind:this={list} {onkeydown}>
		{#each sections as section (section.name)}
			<div role="group" aria-label={section.name || undefined}>
				{#if section.name}<span aria-hidden="true">{section.name}</span>{/if}
				{#each section.items as item, i (i)}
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
		min-width: 10rem;
		overflow-y: auto;
		padding: var(--space-1);
		border-radius: var(--radius-sm);
		background: var(--bg-main);
		box-shadow: var(--shadow-popover);
	}
	div[role="group"] {
		display: flex;
		flex-direction: column;
	}
	div[role="group"] + div[role="group"] {
		margin-top: var(--space-2);
	}
	span {
		padding: var(--space-1) var(--space-3);
		color: var(--text-secondary);
		font-size: var(--fs-caption);
		font-weight: var(--fw-bold);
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
