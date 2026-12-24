<script lang="ts" module>
	import type { IconName } from "./icons";

	export interface MenuItem {
		label: string;
		icon?: IconName;
		danger?: boolean;
		disabled?: boolean;
		/** A line above, where another kind of thing starts. */
		separated?: boolean;
		/** Given for one choice out of several. */
		checked?: boolean;
		/** Opens these in place of the list. */
		items?: MenuItem[];
		/** Shown as a button of its own where there is room. */
		always?: boolean;
		run?: () => void;
	}
</script>

<script lang="ts">
	import { tick } from "svelte";
	import { t } from "$/i18n/index.svelte";
	import Icon from "./Icon.svelte";
	import Popover from "./Popover.svelte";

	let { label, items, icon = "more", start = false, look = "plain", hidden = false }: { label: string; items: MenuItem[]; icon?: IconName; start?: boolean; look?: "plain" | "small" | "add" | "photo"; hidden?: boolean } = $props();
	/** Position of the item whose own items are shown. */
	let inside = $state<number | null>(null);
	const shown = $derived(inside === null ? items : (items[inside]?.items ?? items));
	let list = $state<HTMLElement>();
	let popover = $state<ReturnType<typeof Popover>>();
	export const openAt = (x: number, y: number) => popover?.openAt(x, y);
	/** For a press of the right button on what the menu belongs to. `link` when that is a link itself. */
	export function onContext(e: MouseEvent, link = false) {
		// A finger held down selects words, and links and fields have menus of their own.
		if (e.defaultPrevented || !items.length || (e as PointerEvent).pointerType === "touch" || (e.target as Element).closest(`${link ? "" : "a, "}input, textarea, [popover]`)) return;
		e.preventDefault();
		popover?.openAt(e.clientX, e.clientY);
	}

	async function enter(next: number | null) {
		inside = next;
		await tick();
		list?.querySelector("button")?.focus();
	}
	function onkeydown(e: KeyboardEvent, panel: HTMLElement) {
		const options = [...panel.querySelectorAll<HTMLButtonElement>("button:enabled")];
		const at = options.indexOf(document.activeElement as HTMLButtonElement);
		if (e.key === "ArrowLeft" && inside !== null) void enter(null);
		const next = { ArrowDown: at + 1, ArrowUp: at - 1, Home: 0, End: -1 }[e.key];
		if (next === undefined) return;
		e.preventDefault();
		options.at(next % options.length)?.focus();
	}
</script>

<Popover bind:this={popover} {label} {icon} {start} {look} {hidden} role="menu" {onkeydown} onopen={() => (inside = null)}>
	{#snippet children(close)}
		<div bind:this={list}>
			{#if inside !== null}
				<button type="button" role="menuitem" class="up" onclick={() => enter(null)}><Icon name="back" small />{items[inside].label}</button>
			{/if}
			{#each shown as item, i (i)}
				{#if item.separated && i > 0}<hr />{/if}
				<button
					type="button"
					role={item.checked === undefined ? "menuitem" : "menuitemradio"}
					aria-checked={item.checked}
					aria-haspopup={item.items ? "menu" : undefined}
					class:danger={item.danger}
					disabled={item.disabled}
					onclick={() => {
						if (item.items) return void enter(i);
						close();
						item.run?.();
					}}>{#if item.icon}<Icon name={item.icon} small />{/if}<span>{item.label}</span>{#if item.items}<Icon name="forward" small />{:else if item.checked && item.icon}<Icon name="check" small />{/if}</button
				>
			{/each}
			{#if !shown.length}<p>{t("side.none")}</p>{/if}
		</div>
	{/snippet}
</Popover>

<style>
	button {
		display: flex;
		align-items: center;
		gap: var(--space-25);
		width: 100%;
		min-height: var(--row);
		padding: 0 var(--space-25);
		border: 0;
		border-radius: var(--radius-sm);
		background: transparent;
		font-size: var(--row-font);
		text-align: left;
	}
	button > :global(svg) {
		color: var(--text-secondary);
	}
	span {
		flex: 1;
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
	}
	button:hover:enabled,
	button:focus-visible {
		background: var(--bg-hover);
	}
	button:is(:hover:enabled, :focus-visible):not(.danger) > :global(svg) {
		color: var(--text-primary);
	}
	[aria-checked="true"] {
		background: var(--bg-active);
		font-weight: var(--fw-control);
	}
	.danger,
	.danger > :global(svg) {
		color: var(--danger);
	}
	.up {
		color: var(--text-secondary);
		font-weight: var(--fw-control);
	}
	hr {
		height: 1px;
		margin: var(--space-1) var(--space-2);
		border: 0;
		background: var(--line);
	}
	p {
		padding: var(--space-2) var(--space-3);
		color: var(--text-secondary);
		font-size: var(--fs-secondary);
	}
</style>
