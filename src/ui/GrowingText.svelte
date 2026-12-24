<script lang="ts">
	import { type Snippet, untrack } from "svelte";
	import { autosave } from "./autosave.svelte";

	/** Text as long as it needs to be. Saved when typing stops and when the person leaves the field. */
	let { label, value, help, tools, onchange }: { label: string; value: string; help?: string; /** At the right of the label. */ tools?: Snippet; onchange: (text: string) => void } = $props();
	const id = $props.id();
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

<div>
	<div class="top"><label for={id}>{label}</label>{@render tools?.()}</div>
	<textarea {id} rows="2" aria-describedby={help ? `${id}-help` : undefined} bind:value={text} onchange={save}></textarea>
	{#if help}<small id="{id}-help">{help}</small>{/if}
</div>

<style>
	div {
		display: flex;
		flex: 1;
		flex-direction: column;
		gap: 0.3125rem;
		min-width: 0;
		color: var(--text-secondary);
		font-size: var(--fs-caption);
	}
	.top {
		flex-direction: row;
		align-items: center;
		padding: 0 calc(var(--content-inset) + (var(--icon-size) - var(--control-height-sm)) / 2) 0 var(--content-inset);
	}
	label {
		flex: 1;
	}
	small {
		padding: 0 var(--content-inset);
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
