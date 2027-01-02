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
		run?: () => void;
	}
</script>

<script lang="ts">
	import { tick, type Snippet } from "svelte";
	import { t } from "$/i18n/index.svelte";
	import Icon from "./Icon.svelte";
	import Popover from "./Popover.svelte";

	let { label, items, icon = "more", face, unseen = false }: { label: string; items: MenuItem[]; /** Has no button, and is opened from outside. */ unseen?: boolean; icon?: IconName; /** What the button shows beside its icon. */ face?: Snippet } = $props();
	/** Position of the item whose own items are shown. */
	let inside = $state<number | null>(null);
	const shown = $derived(inside === null ? items : (items[inside]?.items ?? items));
	let list = $state<HTMLElement>();
	let popover = $state<ReturnType<typeof Popover>>();
	/** For a press of the right button on what the menu belongs to. `link` when that is a link itself. */
	export function onContext(e: MouseEvent, link = false) {
		// A finger held down selects words, and links and fields have menus of their own.
		if (!items.length || (e as PointerEvent).pointerType === "touch" || (e.target as Element).closest(`${link ? "" : "a, "}input, textarea, [popover]`)) return;
		e.preventDefault();
		popover?.openAt(e.clientX, e.clientY);
	}

	export const openAt = (x: number, y: number) => popover?.openAt(x, y);

	/** Context Menu key and Shift+F10 mirror a right click on the focused control. */
	export function onContextKey(e: KeyboardEvent, inPopover = false) {
		if (e.defaultPrevented || !items.length || (e.key !== "ContextMenu" && !(e.shiftKey && e.key === "F10"))) return;
		const target = e.target instanceof HTMLElement ? e.target : document.activeElement;
		if (!(target instanceof HTMLElement) || target.closest(`input, textarea, a, [role=menu]${inPopover ? "" : ", [popover]"}`)) return;
		e.preventDefault();
		e.stopPropagation();
		const box = target.getBoundingClientRect();
		popover?.openAt(box.left, box.bottom, target);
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

<Popover bind:this={popover} {label} icon={unseen ? undefined : icon} button={face} fit={!!face} role="menu" {onkeydown} onopen={() => (inside = null)}>
	{#snippet children(close)}
		<div bind:this={list}>
			{#if inside !== null}
				<button type="button" role="menuitem" class="up sc-press sc-press-inset" onclick={() => enter(null)}><Icon name="back" small />{items[inside].label}</button>
			{/if}
			{#each shown as item, i (i)}
				{#if item.separated}<hr />{/if}
				<button
					type="button"
					role={item.checked === undefined ? "menuitem" : "menuitemradio"}
					aria-checked={item.checked}
					aria-haspopup={item.items ? "menu" : undefined}
					class="sc-press sc-press-inset"
					class:danger={item.danger}
					disabled={item.disabled}
					onclick={() => {
						if (item.items) return void enter(i);
						close();
						item.run?.();
					}}>{#if item.icon}<Icon name={item.icon} small />{/if}<span>{item.label}</span>{#if item.items}<Icon name="forward" small />{:else if item.checked}<Icon name="check" small />{/if}</button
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
		gap: var(--space-8);
		width: 100%;
		min-height: var(--height-row);
		padding: 0 var(--space-8);
		border-radius: var(--radius-control);
	}
	button > :global(.icon) {
		color: var(--color-text-soft);
	}
	span {
		flex: 1;
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
	}
	[aria-checked="true"] {
		font: var(--text-body-medium);
	}
	.danger,
	.danger > :global(.icon) {
		color: var(--color-danger-text);
	}
	.up {
		color: var(--color-text-soft);
		font: var(--text-body-medium);
	}
	hr {
		height: var(--stroke-thin);
		margin: var(--space-4);
		border: 0;
		background-color: var(--color-line);
	}
	p {
		padding: var(--space-8);
		color: var(--color-text-soft);
	}
</style>
