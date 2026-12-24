<script lang="ts">
	import type { HTMLInputAttributes } from "svelte/elements";
	import { t } from "$/i18n/index.svelte";
	import Icon from "./Icon.svelte";

	interface Props extends Omit<HTMLInputAttributes, "value"> {
		label?: string;
		value: string;
	}
	let { label = t("common.search"), value = $bindable(), ...rest }: Props = $props();
	let input = $state<HTMLInputElement>();
</script>

<div>
	<Icon name="search" />
	<input bind:this={input} type="search" aria-label={label} placeholder={label} autocomplete="off" spellcheck="false" bind:value {...rest} />
	{#if value}<button type="button" aria-label={t("common.clear")} title={t("common.clear")} onclick={() => ((value = ""), input?.focus())}><Icon name="close" small /></button>{/if}
</div>

<style>
	div {
		display: flex;
		flex: 1;
		align-items: center;
		gap: var(--icon-gap);
		min-width: 0;
		height: var(--control-height);
		padding: 0 var(--space-1) 0 var(--space-25);
		border-radius: var(--radius-sm);
		background: var(--field, var(--bg-main));
		color: var(--text-secondary);
		--icon-size: 1rem;
	}
	div:has(input:focus-visible) {
		outline: 2px solid var(--focus-ring);
		outline-offset: -2px;
	}
	input {
		flex: 1;
		width: 100%;
		min-width: 0;
		padding: 0;
		border: 0;
		outline: 0;
		appearance: none;
		background: transparent;
		color: var(--text-primary);
		font-size: var(--fs-field);
	}
	input::placeholder {
		color: var(--text-tertiary);
	}
	input::-webkit-search-cancel-button {
		display: none;
	}
	button {
		display: grid;
		flex-shrink: 0;
		place-items: center;
		width: 1.75rem;
		height: 1.75rem;
		padding: 0;
		border: 0;
		border-radius: var(--radius-xs);
		background: transparent;
	}
	button:hover {
		background: var(--bg-hover);
	}
</style>
