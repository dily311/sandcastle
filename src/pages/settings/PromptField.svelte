<script lang="ts">
	import type { UtilityPromptsV1_Serialize as Prompts } from "$/lib/bindings";
	import { useApp } from "$/app/state.svelte";
	import { t } from "$/i18n/index.svelte";
	import Icon from "$/ui/Icon.svelte";

	/** One of the app's own instructions, folded until it is wanted. */
	let { name }: { name: keyof Prompts } = $props();
	const app = useApp();
	const formats = app.commands.promptFormatsV1();
	/** An empty prompt goes back to the one the app came with. */
	async function save(field: HTMLTextAreaElement) {
		await app.savePrompt(name, field.value);
		if (app.settings) field.value = app.settings.utilityPrompts[name];
	}
</script>

{#if app.settings}
	<details>
		<summary><Icon name="forward" small />{t(`prompts.${name}`)}</summary>
		<textarea rows="8" aria-label={t(`prompts.${name}`)} value={app.settings.utilityPrompts[name]} onchange={e => save(e.currentTarget)}></textarea>
		{#if name === "memoryExtract" || name === "memoryCompress"}
			{#await formats then fixed}<p>{t("prompts.fixed")}</p><pre>{fixed[name]}</pre>{/await}
		{/if}
	</details>
{/if}

<style>
	summary {
		display: flex;
		align-items: center;
		gap: var(--space-2);
		min-height: var(--touch-target);
		font-weight: var(--fw-medium);
		cursor: pointer;
		list-style: none;
	}
	summary::-webkit-details-marker {
		display: none;
	}
	summary > :global(svg) {
		color: var(--text-secondary);
		transition: transform 0.15s;
	}
	details[open] > summary > :global(svg) {
		transform: rotate(90deg);
	}
	p,
	pre {
		color: var(--text-secondary);
		font-size: var(--fs-caption);
	}
	pre {
		margin: var(--space-2) 0 var(--space-3);
		white-space: pre-wrap;
		overflow-wrap: anywhere;
	}
	textarea {
		display: block;
		width: 100%;
		max-height: 60vh;
		margin-bottom: var(--space-3);
		padding: var(--space-3);
		border: 0;
		border-radius: var(--radius-sm);
		background: var(--field);
		color: var(--text-primary);
		font-size: var(--fs-secondary);
		line-height: 1.6;
		resize: vertical;
	}
</style>
