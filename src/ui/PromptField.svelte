<script lang="ts">
	import SettingRow from "./SettingRow.svelte";

	/** Instructions for the AI, folded away under their name. Emptied, they are those of the app again. */
	let { label, help, value, onsave }: { label: string; help?: string; value: string; onsave: (text: string) => void } = $props();
	let open = $state(false);
</script>

<div>
	<SettingRow {label} {help} expanded={open} onclick={() => (open = !open)} />
	{#if open}<textarea aria-label={label} {value} spellcheck="false" onchange={e => onsave(e.currentTarget.value)}></textarea>{/if}
</div>

<style>
	textarea {
		display: block;
		width: 100%;
		min-height: 5.25rem;
		max-height: 60vh;
		margin-bottom: var(--space-3);
		padding: 0.5625rem var(--content-inset);
		border: 1px solid var(--edge);
		border-radius: var(--radius-sm);
		background: var(--field, var(--bg-sunken));
		color: var(--text-primary);
		font-size: var(--fs-field);
		line-height: 1.6;
		resize: vertical;
		field-sizing: content;
	}
</style>
