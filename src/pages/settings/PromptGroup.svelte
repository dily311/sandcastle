<script lang="ts">
	import type { UtilityPromptsV1_Serialize as Prompts } from "$/lib/bindings";
	import { useApp } from "$/app/state.svelte";
	import { t } from "$/i18n/index.svelte";
	import Button from "$/ui/Button.svelte";
	import Dialog from "$/ui/Dialog.svelte";
	import Icon from "$/ui/Icon.svelte";
	import Row from "./Row.svelte";

	type Name = keyof Prompts;
	/** The instructions of one feature. They are listed and changed in a window of their own. */
	let { label, names }: { label: string; names: readonly Name[] } = $props();
	const app = useApp();
	/** The host keeps its own instructions. */
	const remote = Boolean(app.transport.remote);
	let listing = $state(false);
	let name = $state<Name | null>(null);
	let text = $state("");
	const saved = (one: Name) => app.settings?.utilityPrompts[one] ?? "";
	function edit(one: Name) {
		name = one;
		text = saved(one);
	}
	function open() {
		listing = true;
		// One alone needs no list.
		if (names.length === 1) edit(names[0]);
	}
	/** Leaving keeps what was written, whichever way it was left. */
	function leave() {
		if (name && !remote && text !== saved(name)) void app.savePrompt(name, text);
		name = null;
	}
	/** An empty prompt goes back to the one the app came with. */
	async function reset(one: Name) {
		await app.savePrompt(one, "");
		if (name === one) text = saved(one);
	}
</script>

<Row {label}><Button aria-label={t("settings.manageOf", { name: label })} onclick={open}>{t("side.manage")}</Button></Row>
{#if listing}
	<Dialog title={name ? t(`prompts.${name}`) : label} wide onclose={() => (leave(), (listing = false))}>
		{#if name}
			{@const one = name}
			<p>{t(remote ? "prompts.remote" : `prompts.${one}.help`)}</p>
			<textarea rows="14" aria-label={t(`prompts.${one}`)} disabled={remote} bind:value={text} {@attach element => element.focus()}></textarea>
			{#if one === "memoryExtract" || one === "memoryCompress"}
				{#await app.commands.promptFormatsV1() then fixed}<p>{t("prompts.fixed")}</p><pre>{fixed[one]}</pre>{/await}
			{/if}
			<div class="actions">
				{#if names.length > 1}<Button onclick={leave}><Icon name="back" small />{t("prompts.list")}</Button>{/if}
				{#if !remote}<Button onclick={() => reset(one)}>{t("prompts.reset")}</Button>{/if}
				<Button look="primary" onclick={e => e.currentTarget.closest("dialog")?.close()}>{t("prompts.done")}</Button>
			</div>
		{:else}
			<ul class="sc-rows" aria-label={label}>
				{#each names as one (one)}<li><button type="button" class="sc-press sc-press-inset" onclick={() => edit(one)}><span><b>{t(`prompts.${one}`)}</b><small>{t(`prompts.${one}.help`)}</small></span><Icon name="forward" small /></button></li>{/each}
			</ul>
		{/if}
	</Dialog>
{/if}

<style>
	p,
	pre,
	small {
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
	ul {
		margin: 0;
		padding: 0;
		list-style: none;
	}
	li > button {
		display: flex;
		align-items: center;
		gap: var(--space-12);
		width: 100%;
		min-height: var(--height-setting);
		padding: var(--space-6) 0;
		text-align: left;
	}
	li > button > :global(.icon) {
		color: var(--color-text-faint);
	}
	span {
		display: flex;
		flex: 1;
		flex-direction: column;
		min-width: 0;
	}
	b {
		font: var(--text-body-medium);
	}
	.actions {
		display: flex;
		flex-wrap: wrap;
		gap: var(--space-8);
	}
	.actions > :global(:last-child) {
		margin-left: auto;
	}
</style>
