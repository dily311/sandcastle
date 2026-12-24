<script lang="ts">
	import { rem } from "./screen";

	/** The border of a column that can be dragged. Widths are in rem. `edge` is the side of the column it stands at. */
	let { label, edge, value, min, max, normal, onresize, onend }: { label: string; edge: "left" | "right"; value: number; min: number; max: number; normal: number; onresize: (value: number) => void; onend: () => void } = $props();
	let dragging = $state(false);
	const towards = $derived(edge === "right" ? 1 : -1);
	const set = (next: number) => onresize(Math.min(max, Math.max(min, next)));

	function onpointerdown(start: PointerEvent) {
		if (start.button !== 0) return;
		start.preventDefault();
		const handle = start.currentTarget as HTMLElement;
		const [from, unit] = [value, rem()];
		handle.setPointerCapture?.(start.pointerId);
		dragging = true;
		const move = (e: PointerEvent) => set(from + ((e.clientX - start.clientX) / unit) * towards);
		const stop = () => {
			dragging = false;
			handle.removeEventListener("pointermove", move);
			for (const end of ends) handle.removeEventListener(end, stop);
			onend();
		};
		const ends = ["pointerup", "pointercancel"] as const;
		handle.addEventListener("pointermove", move);
		for (const end of ends) handle.addEventListener(end, stop);
	}
	function onkeydown(e: KeyboardEvent) {
		const step = { ArrowLeft: -1, ArrowRight: 1 }[e.key];
		if (!step) return;
		e.preventDefault();
		set(value + step * towards);
		onend();
	}
</script>

<!-- svelte-ignore a11y_no_noninteractive_tabindex, a11y_no_noninteractive_element_interactions -->
<div
	class={edge}
	class:dragging
	role="separator"
	tabindex="0"
	aria-orientation="vertical"
	aria-label={label}
	aria-valuenow={Math.round(value * 16)}
	aria-valuemin={min * 16}
	aria-valuemax={Math.round(max * 16)}
	{onpointerdown}
	{onkeydown}
	ondblclick={() => (onresize(normal), onend())}
></div>

<style>
	div {
		position: absolute;
		z-index: var(--z-sidebar);
		top: 0;
		bottom: 0;
		width: 0.75rem;
		outline: 0;
		cursor: col-resize;
		touch-action: none;
	}
	.right {
		right: -0.375rem;
	}
	.left {
		left: -0.375rem;
	}
	div::after {
		position: absolute;
		inset: 0 auto 0 calc(50% - 1px);
		width: 2px;
		background: var(--bg-active);
		content: "";
		opacity: 0;
		transition: opacity var(--motion-fast);
	}
	div:hover::after,
	div:focus-visible::after,
	.dragging::after {
		opacity: 1;
	}
	div:focus-visible::after {
		background: var(--focus-ring);
	}
</style>
