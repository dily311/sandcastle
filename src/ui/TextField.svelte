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
		<textarea {rows} bind:value placeholder={rest.placeholder} spellcheck="false" autocomplete="off"></textarea>
	{:else}
		<input type="text" autocomplete="off" spellcheck="false" bind:value {...rest} />
	{/if}
</label>

<style>
	label {
		display: flex;
		flex-direction: column;
		gap: var(--space-1);
		min-width: 0;
		color: var(--text-secondary);
		font-size: var(--fs-secondary);
	}
	input,
	textarea {
		width: 100%;
		min-height: var(--control-height);
		padding: 0 var(--space-3);
		border: 0;
		border-radius: var(--radius-sm);
		background: var(--field, var(--bg-main));
		color: var(--text-primary);
		font-size: var(--fs-field);
	}
	:is(input, textarea)::placeholder {
		color: var(--text-tertiary);
	}
	textarea {
		padding-block: var(--space-2);
		resize: vertical;
	}
</style>
