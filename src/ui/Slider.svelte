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
		<button type="button" title={t("slider.reset")} onclick={() => (value = null)}>{value.toLocaleString(language(), { minimumFractionDigits: digits, maximumFractionDigits: digits })}</button>
	{/if}
	<input {id} type="range" style:--at="{((value ?? rest) - min) / (max - min) * 100}%" {min} {max} {step} value={value ?? rest} aria-valuetext={value === null ? unset : undefined} oninput={e => (value = e.currentTarget.valueAsNumber)} />
</div>

<style>
	div {
		display: grid;
		grid-template-columns: 1fr auto;
		align-items: center;
		gap: 0 var(--space-2);
		font-size: var(--fs-secondary);
	}
	output,
	button {
		padding: 0 0.375rem;
		border: 0;
		border-radius: 0.25rem;
		background: transparent;
		color: var(--text-secondary);
		font-variant-numeric: tabular-nums;
	}
	button:hover {
		background: var(--bg-hover);
	}
	input {
		grid-column: 1 / -1;
		width: 100%;
		height: 1.75rem;
		margin: 0;
		appearance: none;
		background: transparent;
		/* Sliding is not opening a drawer. */
		touch-action: none;
	}
	input::-webkit-slider-runnable-track {
		height: 0.375rem;
		border-radius: 0.1875rem;
		background: linear-gradient(to right, var(--accent) var(--at), var(--bg-active) var(--at));
	}
	input::-webkit-slider-thumb {
		appearance: none;
		width: 1.125rem;
		height: 1.125rem;
		margin-top: -0.375rem;
		border: 2px solid var(--bg-main);
		border-radius: 0.375rem;
		background: var(--accent);
		box-shadow: var(--shadow-popover);
	}
</style>
