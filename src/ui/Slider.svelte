<script lang="ts">
	import { t } from "$/i18n/index.svelte";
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
	const shown = $derived(value === null ? "" : String(Number(value.toFixed(digits))));

	/** Any number in reach, also between the steps of the handle. */
	function type(field: HTMLInputElement) {
		const typed = field.valueAsNumber;
		if (field.value === "" && !field.validity.badInput) value = null;
		else if (Number.isFinite(typed)) value = Number(Math.min(max, Math.max(min, typed)).toFixed(digits));
		field.value = shown;
	}
	function onkeydown(e: KeyboardEvent & { currentTarget: HTMLInputElement }) {
		if (e.key !== "Enter" && e.key !== "Escape") return;
		e.preventDefault();
		e.stopPropagation();
		if (e.key === "Escape") e.currentTarget.value = shown;
		e.currentTarget.blur();
	}
</script>

<div class="slider">
	<label for={id} title={help}>{label}</label>
	<input class="value" type="number" inputmode={digits ? "decimal" : "numeric"} aria-label={t("slider.type", { name: label })} title={t("slider.type", { name: label })} {min} {max} step="any" placeholder={unset} value={shown} onfocus={e => e.currentTarget.select()} onchange={e => type(e.currentTarget)} {onkeydown} />
	<IconButton icon="refresh" label={t("slider.resetOf", { name: label })} disabled={value === null} onclick={() => (value = null)} />
	<input {id} class="track" type="range" style:--at="{(Math.min(max, Math.max(min, value ?? rest)) - min) / (max - min) * 100}%" {min} {max} {step} value={value ?? rest} aria-valuetext={value === null ? unset : undefined} oninput={e => (value = e.currentTarget.valueAsNumber)} />
</div>

<style>
	.slider {
		display: grid;
		grid-template-columns: 1fr auto auto;
		align-items: center;
		gap: 0 var(--space-4);
	}
	/* Words until it is pressed, then a field. */
	.slider input.value[type="number"] {
		width: auto;
		min-width: var(--space-48);
		min-height: var(--height-pill);
		padding: 0 var(--space-6);
		border-radius: var(--radius-control);
		background-color: transparent;
		color: var(--color-text-soft);
		font: var(--text-body);
		font-variant-numeric: tabular-nums;
		text-align: right;
		cursor: text;
		field-sizing: content;
		appearance: textfield;
	}
	.slider input.value[type="number"]:is(:hover, :focus) {
		background-color: var(--color-input);
		color: var(--color-text);
	}
	.value::placeholder {
		color: inherit;
	}
	.value::-webkit-inner-spin-button {
		display: none;
	}
	/* The icon ends where the track ends. */
	.slider > :global(button) {
		margin-right: calc(var(--space-2) - var(--bleed-icon));
		--height-control: var(--height-pill);
	}
	.track {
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
	.track::-webkit-slider-runnable-track {
		height: var(--height-meter);
		border-radius: var(--radius-round);
		background: linear-gradient(to right, var(--color-accent) var(--at), var(--color-line-strong) var(--at));
	}
	.track::-webkit-slider-thumb {
		appearance: none;
		width: var(--size-knob);
		height: var(--size-knob);
		margin-top: calc((var(--height-meter) - var(--size-knob)) / 2);
		border: var(--stroke-thick) solid var(--color-background);
		border-radius: var(--radius-small);
		background-color: var(--color-accent);
	}
</style>
