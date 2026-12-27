<script lang="ts">
	import { untrack } from "svelte";
	import type { LibraryItemV1_Serialize as Item } from "$/lib/bindings";
	import { useApp } from "$/app/state.svelte";
	import { t } from "$/i18n/index.svelte";
	import { autosave } from "$/ui/autosave.svelte";
	import { documentOf } from "./writings";

	/** A sheet to read and write on. Saved while it is written. */
	let { item }: { item: Item } = $props();
	const { library } = useApp();
	let text = $state(untrack(() => documentOf(item).text));
	function save() {
		const now = library.get(item.id);
		if (now && documentOf(now).text !== text) return library.save(now, { dataJson: JSON.stringify({ text }) });
	}
	autosave(() => text, save);
</script>

<textarea aria-label={t("library.text")} placeholder={t("library.text")} bind:value={text}></textarea>

<style>
	textarea {
		width: 100%;
		min-height: 60vh;
		padding: var(--space-24);
		border-radius: var(--radius-card);
		background-color: var(--color-card);
		color: var(--color-text);
		font: var(--text-story);
		resize: none;
		field-sizing: content;
	}
	textarea:focus-visible {
		outline: 0;
	}
</style>
