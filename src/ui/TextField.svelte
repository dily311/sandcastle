<script lang="ts">
	import type { HTMLInputAttributes } from "svelte/elements";

	interface Props extends Omit<HTMLInputAttributes, "value"> {
		label: string;
		value: string;
		/** Many lines, for pasted files. */
		rows?: number;
		/** The label is already beside the field. */
		bare?: boolean;
	}
	let { label, value = $bindable(), rows, bare = false, ...rest }: Props = $props();
</script>

<label>
	<span class:sr-only={bare}>{label}</span>
	{#if rows}
		<textarea class="sc-edge sc-field" {rows} bind:value disabled={rest.disabled} placeholder={rest.placeholder} spellcheck="false" autocomplete="off"></textarea>
	{:else}
		<input class="sc-edge sc-field" type="text" autocomplete="off" spellcheck="false" bind:value {...rest} />
	{/if}
</label>

<style>
	label {
		display: flex;
		flex-direction: column;
		gap: var(--space-4);
		min-width: 0;
		color: var(--color-text-soft);
	}
	input,
	textarea {
		width: 100%;
		min-height: var(--height-button);
		padding: 0 var(--space-10);
		border-radius: var(--radius-control);
		background-color: var(--color-input);
		color: var(--color-text);
	}
	textarea {
		padding-block: var(--space-10);
		resize: vertical;
	}
</style>
