<script lang="ts">
	import { untrack } from "svelte";
	import { autosave } from "./autosave.svelte";

	/** Text as long as it needs to be. Saved when typing stops and when the person leaves the field. */
	let { label, value, onchange }: { label: string; value: string; onchange: (text: string) => void } = $props();
	let text = $state(untrack(() => value));
	let seen = untrack(() => value);
	// Words from outside come in only where nothing was typed since.
	$effect(() => {
		const now = value;
		untrack(() => {
			if (text === seen) text = now;
			seen = now;
		});
	});
	const save = () => void (text !== seen && onchange(text));
	autosave(() => text, save);
</script>

<label>
	<span>{label}</span>
	<textarea rows="2" bind:value={text} onchange={save}></textarea>
</label>

<style>
	label {
		display: flex;
		flex: 1;
		flex-direction: column;
		gap: 0.3125rem;
		min-width: 0;
		color: var(--text-secondary);
		font-size: var(--fs-caption);
	}
	textarea {
		width: 100%;
		min-height: 6rem;
		max-height: 60vh;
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
