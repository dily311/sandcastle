<script lang="ts">
	import Icon from "./Icon.svelte";

	let { label, value = $bindable() }: { label: string; value: string } = $props();
</script>

<label class="sc-field">
	<Icon name="search" /><span class="sr-only">{label}</span>
	<input type="search" placeholder={label} autocomplete="off" bind:value />
</label>

<style>
	label {
		display: flex;
		flex: 1;
		align-items: center;
		gap: var(--space-8);
		min-width: 0;
		min-height: var(--height-control);
		padding: 0 var(--space-10);
		border-radius: var(--radius-control);
		background-color: var(--color-input);
		color: var(--color-text-faint);
		cursor: text;
	}
	input {
		flex: 1;
		min-width: 0;
		outline: 0;
		color: var(--color-text);
	}
</style>
