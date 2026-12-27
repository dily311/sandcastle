<script lang="ts">
	import { language, t } from "$/i18n/index.svelte";

	interface Props {
		label: string;
		help?: string;
		/** Null leaves the choice to the provider. */
		value: number | null;
		min: number;
		max: number;
		step: number;
		/** Where the handle rests while nothing is chosen. */
		rest: number;
		/** Said in place of a number then. */
		unset?: string;
	}
	let { label, help, value = $bindable(), min, max, step, rest, unset = t("slider.unset") }: Props = $props();
	const id = $props.id();
	const digits = $derived(step < 1 ? 2 : 0);
</script>

<div>
	<label for={id} title={help}>{label}</label>
	{#if value === null}
		<output for={id}>{unset}</output>
	{:else}
		<button type="button" class="sc-press" title={t("slider.reset")} onclick={() => (value = null)}>{value.toLocaleString(language(), { minimumFractionDigits: digits, maximumFractionDigits: digits })}</button>
	{/if}
	<input {id} type="range" style:--at="{((value ?? rest) - min) / (max - min) * 100}%" {min} {max} {step} value={value ?? rest} aria-valuetext={value === null ? unset : undefined} oninput={e => (value = e.currentTarget.valueAsNumber)} />
</div>

<style>
	div {
		display: grid;
		grid-template-columns: 1fr auto;
		align-items: center;
		gap: 0 var(--space-8);
	}
	output,
	button {
		padding: 0 var(--space-6);
		border-radius: var(--radius-small);
		color: var(--color-text-soft);
		font-variant-numeric: tabular-nums;
	}
	input {
		grid-column: 1 / -1;
		width: 100%;
		height: var(--height-control-small);
		margin: 0;
		appearance: none;
		background: transparent;
		cursor: pointer;
		/* Sliding is not opening a drawer. */
		touch-action: none;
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
