<script lang="ts">
	import type { UtilityPromptsV1_Serialize as Prompts } from "$/lib/bindings";
	import { useApp } from "$/app/state.svelte";
	import { t } from "$/i18n/index.svelte";
	import Icon from "$/ui/Icon.svelte";

	/** One of the app's own instructions, folded until it is wanted. */
	let { name }: { name: keyof Prompts } = $props();
	const app = useApp();
	const formats = app.commands.promptFormatsV1();
	/** The host keeps its own instructions. */
	const remote = Boolean(app.transport.remote);
	/** An empty prompt goes back to the one the app came with. */
	async function save(field: HTMLTextAreaElement) {
		await app.savePrompt(name, field.value);
		if (app.settings) field.value = app.settings.utilityPrompts[name];
	}
</script>

{#if app.settings}
	<details>
		<summary><span>{t(`prompts.${name}`)}</span><Icon name="forward" small /></summary>
		<textarea rows="8" aria-label={t(`prompts.${name}`)} disabled={remote} value={app.settings.utilityPrompts[name]} onchange={e => save(e.currentTarget)}></textarea>
		{#if name === "memoryExtract" || name === "memoryCompress"}
			{#await formats then fixed}<p>{t("prompts.fixed")}</p><pre>{fixed[name]}</pre>{/await}
		{/if}
	</details>
{/if}

<style>
	/* Lines part them, like the other rows of a card. */
	details + :global(.row),
	details:not(:first-child) {
		border-top: var(--stroke-thin) solid var(--color-line);
	}
	summary {
		display: flex;
		align-items: center;
		gap: var(--space-8);
		min-height: var(--height-setting);
		cursor: pointer;
		list-style: none;
	}
	summary::-webkit-details-marker {
		display: none;
	}
	span {
		flex: 1;
	}
	summary > :global(.icon) {
		color: var(--color-text-faint);
		transition: rotate var(--motion-hover) var(--ease-in-out);
	}
	details[open] > summary > :global(.icon) {
		rotate: 90deg;
	}
	p,
	pre {
		color: var(--color-text-soft);
		font: var(--text-caption);
	}
	pre {
		margin: var(--space-8) 0 var(--space-12);
		white-space: pre-wrap;
		overflow-wrap: anywhere;
	}
	textarea:disabled {
		color: var(--color-text-soft);
		cursor: default;
	}
	textarea {
		display: block;
		width: 100%;
		max-height: 60vh;
		margin-bottom: var(--space-12);
		padding: var(--space-12);
		border: 0;
		border-radius: var(--radius-control);
		background: var(--color-input);
		color: var(--color-text);
		font: var(--text-body);
		resize: vertical;
	}
</style>
