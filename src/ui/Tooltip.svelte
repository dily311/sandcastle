<script lang="ts">
	import type { Snippet } from "svelte";

	/** Explains what is under the mouse, in focus, or pressed. A press keeps it open. */
	let { label, trigger, plain = false, children }: { label: string; trigger: Snippet; /** Only the mark itself, with no room around it to press. */ plain?: boolean; children: Snippet } = $props();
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
	class:sc-press={!plain}
	class:plain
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
		border-radius: var(--radius-small);
		cursor: help;
	}
	.plain {
		padding: 0;
		background: none;
	}
	div {
		position: fixed;
		inset: auto;
		width: max-content;
		max-width: var(--width-tooltip);
		margin: 0;
		padding: var(--space-8) var(--space-10);
		border: 0;
		border-radius: var(--radius-control);
		background-color: var(--color-inverse);
		color: var(--color-on-inverse);
		font: var(--text-caption);
		pointer-events: none;
	}
</style>
