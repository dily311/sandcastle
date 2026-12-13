<script lang="ts">
	import { CircleHelp } from "@lucide/svelte";

	interface Props {
		text: string;
		label?: string;
	}
	let { text, label = text }: Props = $props();

	let btnEl = $state<HTMLButtonElement | null>(null);
	let hovering = $state(false);
	let focused = $state(false);
	let pinned = $state(false);
	const open = $derived(hovering || focused || pinned);
	let style = $state({ left: 8, width: 260, top: null as number | null, bottom: null as number | null });
	const tipId = $props.id();

	function portal(node: HTMLElement) {
		const host = node.parentElement?.closest("dialog[open]") ?? document.body;
		host.appendChild(node);
		return { destroy: () => node.remove() };
	}

	function place() {
		if (!btnEl || typeof window === "undefined") return;
		const r = btnEl.getBoundingClientRect();
		const margin = 8;
		const width = Math.min(280, Math.max(180, window.innerWidth - margin * 2));
		const center = r.left + r.width / 2 - width / 2;
		const left = Math.max(margin, Math.min(center, window.innerWidth - width - margin));
		if (r.top >= 120) {
			style = { left, width, top: null, bottom: window.innerHeight - r.top + 8 };
		} else {
			style = { left, width, top: r.bottom + 8, bottom: null };
		}
	}

	$effect(() => {
		if (!open) return;
		place();
		if (!pinned) return;
		const onDown = (e: PointerEvent) => {
			if (!btnEl?.contains(e.target as Node)) pinned = false;
		};
		const onKey = (e: KeyboardEvent) => {
			if (e.key === "Escape") pinned = false;
		};
		window.addEventListener("pointerdown", onDown);
		window.addEventListener("keydown", onKey);
		return () => {
			window.removeEventListener("pointerdown", onDown);
			window.removeEventListener("keydown", onKey);
		};
	});
</script>

<button
	type="button"
	class="help-tip-btn"
	aria-label={label}
	aria-describedby={open ? tipId : undefined}
	aria-expanded={open}
	bind:this={btnEl}
	onmouseenter={() => {
		hovering = true;
		place();
	}}
	onmouseleave={() => (hovering = false)}
	onfocus={() => {
		focused = true;
		place();
	}}
	onblur={() => (focused = false)}
	onclick={(e) => {
		e.stopPropagation();
		pinned = !pinned;
		if (pinned) place();
	}}
>
	<CircleHelp size={14} />
</button>

<div style="display:contents">
	{#if open}
		<div
			id={tipId}
			class="help-tip-box"
			role="tooltip"
			use:portal
			style:left="{style.left}px"
			style:width="{style.width}px"
			style:top={style.top != null ? `${style.top}px` : undefined}
			style:bottom={style.bottom != null ? `${style.bottom}px` : undefined}
		>
			{text}
		</div>
	{/if}
</div>

<style>
	.help-tip-btn {
		display: inline-flex;
		align-items: center;
		justify-content: center;
		width: 20px;
		height: 20px;
		padding: 0;
		border: none;
		border-radius: 999px;
		background: transparent;
		color: var(--text-faint);
		cursor: help;
		flex-shrink: 0;
	}
	.help-tip-btn:hover,
	.help-tip-btn:focus-visible {
		color: var(--text);
		background: var(--surface-hover);
		outline: none;
	}
	.help-tip-box {
		position: fixed;
		z-index: 1200;
		padding: var(--space-2) var(--space-3);
		border: 1px solid var(--border);
		border-radius: var(--radius-md);
		background: var(--surface-solid, var(--surface));
		color: var(--text);
		box-shadow: var(--shadow-lg);
		font-size: var(--text-xs);
		line-height: 1.45;
		pointer-events: none;
	}
</style>
