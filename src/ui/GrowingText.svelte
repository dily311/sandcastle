<script lang="ts">
	import { untrack } from "svelte";

	/** Text as long as it needs to be. Saved when the person leaves the field. */
	let { label, value, onchange }: { label: string; value: string; onchange: (text: string) => void } = $props();
	let text = $state(untrack(() => value));
	$effect(() => {
		text = value;
	});
</script>

<label>
	<span>{label}</span>
	<textarea rows="2" bind:value={text} onchange={() => onchange(text)}></textarea>
</label>

<style>
	label {
		display: flex;
		flex: 1;
		flex-direction: column;
		gap: var(--space-1);
		min-width: 0;
		color: var(--text-secondary);
		font-size: var(--fs-secondary);
	}
	textarea {
		width: 100%;
		max-height: 60vh;
		padding: var(--space-3);
		border: 0;
		border-radius: var(--radius-sm);
		background: var(--bg-sunken);
		color: var(--text-primary);
		font-size: var(--fs-body);
		line-height: 1.6;
		resize: vertical;
		field-sizing: content;
	}
</style>
