<script lang="ts">
	import { untrack } from "svelte";
	import type { LibraryItemV1_Serialize as Item } from "$/lib/bindings";
	import { listed } from "$/app/slash/commands";
	import { useApp } from "$/app/state.svelte";
	import { t, type TextKey } from "$/i18n/index.svelte";
	import { autosave } from "$/ui/autosave.svelte";
	import TextField from "$/ui/TextField.svelte";
	import { scriptOf } from "./writings";

	/** Commands of STscript, run by hand from the menu beside the field of a story. */
	let { item }: { item: Item } = $props();
	const { library } = useApp();
	let script = $state(untrack(() => scriptOf(item)));
	const written = $derived(JSON.stringify(script));
	function save() {
		const now = library.get(item.id);
		if (now && JSON.stringify(scriptOf(now)) !== written) return library.save(now, { dataJson: written });
	}
	autosave(() => written, save);
</script>

<p>{t("scripts.how")}</p>
<TextField label={t("scripts.about")} bind:value={script.about} />
<label>
	{t("scripts.code")}
	<textarea class="sc-edge sc-field" spellcheck="false" autocomplete="off" placeholder={"/getvar 체력 | /echo {{pipe}}"} bind:value={script.code}></textarea>
</label>
<details>
	<summary>{t("scripts.commands")}</summary>
	<dl>{#each Object.keys(listed) as name (name)}<dt>/{name}</dt><dd>{t(`slash.do.${name}` as TextKey)}</dd>{/each}</dl>
</details>

<style>
	p,
	label {
		color: var(--color-text-soft);
	}
	label {
		display: flex;
		flex-direction: column;
		gap: var(--space-4);
	}
	textarea {
		width: 100%;
		min-height: 14rem;
		max-height: 60vh;
		padding: var(--space-12);
		border-radius: var(--radius-card);
		background-color: var(--color-input);
		color: var(--color-text);
		font: var(--text-code);
		resize: vertical;
		field-sizing: content;
	}
	summary {
		color: var(--color-text-soft);
		cursor: pointer;
	}
	dl {
		display: grid;
		grid-template-columns: auto 1fr;
		gap: var(--space-4) var(--space-12);
		margin: var(--space-8) 0 0;
	}
	dt {
		font: var(--text-code);
	}
	dd {
		margin: 0;
		color: var(--color-text-soft);
	}
</style>
