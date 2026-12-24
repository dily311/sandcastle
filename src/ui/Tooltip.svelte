<script lang="ts">
	import type { Snippet } from "svelte";

	/** Explains what is under the mouse, in focus, or pressed. A press keeps it open. */
	let { label, trigger, children }: { label: string; trigger: Snippet; children: Snippet } = $props();
	const id = $props.id();
	const GAP = 8;
	let button = $state<HTMLButtonElement>();
	let over = $state(false);
	let focused = $state(false);
	let pinned = $state(false);
	const open = $derived(over || focused || pinned);

	function place(tip: HTMLElement) {
		tip.showPopover?.();
		const box = button!.getBoundingClientRect();
		const { offsetWidth: width, offsetHeight: height } = tip;
		tip.style.left = `${Math.max(GAP, Math.min(box.left + box.width / 2 - width / 2, window.innerWidth - width - GAP))}px`;
		tip.style.top = `${box.top - height - GAP >= GAP ? box.top - height - GAP : box.bottom + GAP}px`;
	}
	function close() {
		over = focused = pinned = false;
	}
</script>

<svelte:window onpointerdown={e => open && !button?.contains(e.target as Node) && close()} onscrollcapture={() => open && close()} />

<button
	type="button"
	aria-label={label}
	aria-describedby={open ? id : undefined}
	bind:this={button}
	onpointerenter={e => e.pointerType === "mouse" && (over = true)}
	onpointerleave={() => (over = false)}
	onfocus={e => (focused = e.currentTarget.matches(":focus-visible"))}
	onblur={() => (focused = false)}
	onclick={() => (pinned = !pinned)}
	onkeydown={e => {
		if (e.key !== "Escape" || !open) return;
		e.stopPropagation();
		close();
	}}>{@render trigger()}</button
>
{#if open}<div {id} role="tooltip" popover="manual" {@attach place}>{@render children()}</div>{/if}

<style>
	button {
		display: grid;
		place-items: center;
		padding: 0;
		border: 0;
		border-radius: 0.375rem;
		background: transparent;
		cursor: help;
	}
	button:hover {
		background: var(--bg-hover);
	}
	div {
		position: fixed;
		inset: auto;
		width: max-content;
		max-width: 17.5rem;
		margin: 0;
		padding: var(--space-2) var(--space-3);
		border: 0;
		border-radius: var(--radius-sm);
		background: var(--bg-raised);
		box-shadow: var(--shadow-popover);
		color: var(--text-primary);
		font-size: var(--fs-caption);
		line-height: 1.5;
		pointer-events: none;
	}
</style>
