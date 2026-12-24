<script lang="ts">
	import { language, t } from "$/i18n/index.svelte";
	import IconButton from "./IconButton.svelte";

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
	const shown = $derived(value === null ? "" : value.toLocaleString(language(), { minimumFractionDigits: digits, maximumFractionDigits: digits, useGrouping: false }));
	function type(field: HTMLInputElement) {
		const typed = parseFloat(field.value.replace(",", "."));
		if (Number.isFinite(typed)) value = Math.min(max, Math.max(min, typed));
		else if (!field.value.trim()) value = null;
		field.value = shown;
	}
</script>

<div>
	<label for={id} title={help}>{label}</label>
	{#if value !== null}<IconButton icon="undo" look="small" label={t("slider.reset", { name: label, value: unset })} onclick={() => (value = null)} />{/if}
	<input class="number" type="text" inputmode="decimal" aria-label={t("slider.value", { name: label })} placeholder={unset} title={value === null ? unset : undefined} value={shown} onchange={e => type(e.currentTarget)} />
	<input {id} type="range" style:--at="{(((value ?? rest) - min) / (max - min)) * 100}%" {min} {max} {step} value={value ?? rest} aria-valuetext={value === null ? unset : undefined} oninput={e => (value = e.currentTarget.valueAsNumber)} />
</div>

<style>
	div {
		display: grid;
		grid-template-columns: 1fr auto 4.5rem;
		align-items: center;
		gap: var(--space-1);
		min-width: 0;
		font-size: var(--fs-secondary);
	}
	.number {
		grid-column: 3;
		width: 100%;
		height: var(--control-height);
		padding: 0 var(--space-2);
		border: 1px solid var(--edge);
		border-radius: var(--radius-sm);
		background: var(--field, var(--bg-sunken));
		font-size: var(--fs-caption);
		font-variant-numeric: tabular-nums;
		text-align: center;
		text-overflow: ellipsis;
	}
	.number::placeholder {
		color: var(--text-tertiary);
	}
	[type="range"] {
		grid-column: 1 / -1;
		width: 100%;
		height: 1.5rem;
		margin: 0;
		appearance: none;
		background: transparent;
		/* Sliding is not opening a drawer. */
		touch-action: none;
	}
	[type="range"]::-webkit-slider-runnable-track {
		height: 0.375rem;
		border-radius: var(--radius-pill);
		background: linear-gradient(to right, var(--accent) var(--at), var(--bg-hover) var(--at));
	}
	[type="range"]::-webkit-slider-thumb {
		appearance: none;
		width: 1rem;
		height: 1rem;
		margin-top: -0.3125rem;
		border: 0.125rem solid var(--surface, var(--bg-sidebar));
		border-radius: var(--radius-2xs);
		background: var(--accent);
	}
	@media (max-width: 900px) {
		.number {
			font-size: var(--fs-field);
		}
	}
</style>
