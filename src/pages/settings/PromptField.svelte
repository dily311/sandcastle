<script lang="ts">
	import type { UtilityPromptsV1_Serialize as Prompts } from "$/lib/bindings";
	import { useApp } from "$/app/state.svelte";
	import { t } from "$/i18n/index.svelte";
	import Button from "$/ui/Button.svelte";
	import Dialog from "$/ui/Dialog.svelte";
	import Row from "./Row.svelte";

	/** One of the app's own instructions. It is changed in a window of its own. */
	let { name }: { name: keyof Prompts } = $props();
	const app = useApp();
	/** The host keeps its own instructions. */
	const remote = Boolean(app.transport.remote);
	const title = $derived(t(`prompts.${name}`));
	let text = $state<string | null>(null);
	const open = () => (text = app.settings?.utilityPrompts[name] ?? "");
	/** An empty prompt goes back to the one the app came with. */
	async function reset() {
		await app.savePrompt(name, "");
		open();
	}
	/** Closing keeps what was written, however the window was closed. */
	function close() {
		if (!remote && text !== null && text !== app.settings?.utilityPrompts[name]) void app.savePrompt(name, text);
		text = null;
	}
</script>

<Row label={title} help={t(`prompts.${name}.help`)}><Button aria-label={t("prompts.changeOf", { name: title })} onclick={open}>{t("prompts.change")}</Button></Row>
{#if text !== null}
	<Dialog {title} wide onclose={close}>
		<p>{t(remote ? "prompts.remote" : `prompts.${name}.help`)}</p>
		<textarea rows="14" aria-label={title} disabled={remote} bind:value={text}></textarea>
		{#if name === "memoryExtract" || name === "memoryCompress"}
			{#await app.commands.promptFormatsV1() then fixed}<p>{t("prompts.fixed")}</p><pre>{fixed[name]}</pre>{/await}
		{/if}
		{#if !remote}<div><Button onclick={reset}>{t("prompts.reset")}</Button><Button look="primary" onclick={e => e.currentTarget.closest("dialog")?.close()}>{t("prompts.done")}</Button></div>{/if}
	</Dialog>
{/if}

<style>
	p,
	pre {
		color: var(--color-text-soft);
		font: var(--text-caption);
	}
	pre {
		margin: 0;
		white-space: pre-wrap;
		overflow-wrap: anywhere;
	}
	textarea {
		width: 100%;
		padding: var(--space-12);
		border: 0;
		border-radius: var(--radius-control);
		background: var(--color-input);
		color: var(--color-text);
		font: var(--text-body);
		resize: vertical;
	}
	textarea:disabled {
		color: var(--color-text-soft);
		cursor: default;
	}
	div {
		display: flex;
		justify-content: space-between;
		gap: var(--space-8);
	}
</style>
