<script lang="ts">
	/** A bare track to slide along. The choice is given once the handle is let go. */
	interface Props {
		label: string;
		value: number;
		min?: number;
		max: number;
		step?: number;
		disabled?: boolean;
		/** Where the handle is while it moves. */
		oninput?: (value: number) => void;
		onchange: (value: number) => void;
	}
	let { label, value, min = 0, max, step = 1, disabled = false, oninput, onchange }: Props = $props();
	let moving = $state<number | null>(null);
	const shown = $derived(Math.min(max, Math.max(min, moving ?? value)));
	const at = $derived(max > min ? ((shown - min) / (max - min)) * 100 : 0);
</script>

<input
	type="range"
	aria-label={label}
	{min}
	{max}
	{step}
	{disabled}
	value={shown}
	style:--at="{at}%"
	oninput={e => {
		moving = e.currentTarget.valueAsNumber;
		oninput?.(moving);
	}}
	onchange={e => {
		moving = null;
		onchange(e.currentTarget.valueAsNumber);
	}}
/>

<style>
	input {
		flex: 1;
		width: 100%;
		min-width: 0;
		height: var(--height-control-small);
		margin: 0;
		appearance: none;
		background: transparent;
		cursor: pointer;
		/* Sliding is not opening a drawer. */
		touch-action: none;
	}
	input:disabled {
		cursor: default;
		opacity: var(--opacity-disabled);
	}
	input::-webkit-slider-runnable-track {
		height: var(--height-meter);
		border-radius: var(--radius-round);
		background: linear-gradient(to right, var(--color-accent) var(--at), var(--color-line-strong) var(--at));
	}
	input::-webkit-slider-thumb {
		appearance: none;
		width: var(--size-knob);
		height: var(--size-knob);
		margin-top: calc((var(--height-meter) - var(--size-knob)) / 2);
		border: var(--stroke-thick) solid var(--color-background);
		border-radius: var(--radius-small);
		background-color: var(--color-accent);
	}
</style>
