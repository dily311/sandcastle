<script lang="ts">
	import type { HTMLInputAttributes } from "svelte/elements";

	interface Props extends Omit<HTMLInputAttributes, "value"> {
		label: string;
		value: string;
		/** Many lines, for pasted files. */
		rows?: number;
		/** The label is already beside the field. */
		bare?: boolean;
		centered?: boolean;
	}
	let { label, value = $bindable(), rows, bare = false, centered = false, ...rest }: Props = $props();
</script>

<label>
	<span class="name" class:sr-only={bare}>{label}</span>
	{#if rows}
		<textarea {rows} bind:value placeholder={rest.placeholder} spellcheck="false" autocomplete="off"></textarea>
	{:else}
		<input type="text" class:centered autocomplete="off" spellcheck="false" bind:value {...rest} />
	{/if}
</label>

<style>
	label {
		display: flex;
		flex-direction: column;
		gap: 0.3125rem;
		min-width: 0;
		color: var(--text-secondary);
		font-size: var(--fs-caption);
	}
	.name:not(.sr-only) {
		padding: 0 var(--content-inset);
	}
	.centered {
		text-align: center;
	}
	input,
	textarea {
		width: 100%;
		min-height: var(--field-height);
		padding: 0 var(--content-inset);
		border: 1px solid var(--edge);
		border-radius: var(--radius-sm);
		background: var(--field, var(--bg-sunken));
		color: var(--text-primary);
		font-size: var(--fs-field);
	}
	:is(input, textarea)::placeholder {
		color: var(--text-tertiary);
	}
	textarea {
		min-height: 6rem;
		padding-block: 0.5625rem;
		line-height: 1.6;
		resize: vertical;
	}
</style>
