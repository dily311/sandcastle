<script lang="ts">
	import { untrack } from "svelte";
	import type { StoryRecordV1_Serialize as Story, StoryVariablesV1_Serialize as Variables, StoryVariableV1_Serialize as Variable } from "$/lib/bindings";
	import { t } from "$/i18n/index.svelte";
	import EmptyState from "$/ui/EmptyState.svelte";
	import Frame from "$/ui/Frame.svelte";
	import IconButton from "$/ui/IconButton.svelte";
	import { showError } from "$/ui/notices.svelte";
	import Switch from "$/ui/Switch.svelte";
	import { useApp } from "../state.svelte";
	import Panel from "./Panel.svelte";
	import VariableSteps from "./VariableSteps.svelte";

	/** Status panels and the values behind them. */
	/** `inline` only shows them, as a part of the story. */
	let { story, inline = false }: { story: Story; inline?: boolean } = $props();
	const app = useApp();
	let now = $state.raw<Variables | null>(null);
	let name = $state("");
	let value = $state("");
	/** The value whose past is shown. */
	let traced = $state<string | null>(null);

	const stamp = $derived(`${app.changes}:${story.updatedAtMs}:${app.personaEpoch}`);
	let shown = untrack(() => app.personaEpoch);
	$effect(() => {
		void stamp;
		untrack(() => {
			if (shown !== app.personaEpoch) {
				shown = app.personaEpoch;
				now = null;
			}
			void load();
		});
	});
	async function load() {
		const epoch = app.personaEpoch;
		try {
			const found = await app.commands.storyVariablesV1(story.id, null, "scene");
			if (epoch === app.personaEpoch) now = found;
		} catch (error) {
			if (epoch === app.personaEpoch) showError(t("error.load"), error);
		}
	}
	const read = (v: Variable): unknown => {
		try {
			return JSON.parse(v.valueJson);
		} catch {
			return v.valueJson;
		}
	};
	const words = (v: Variable) => {
		const known = read(v);
		return known === null ? "" : typeof known === "string" ? known : JSON.stringify(known);
	};
	async function set(key: string, next: unknown) {
		try {
			const { expectedVisibilityEpoch, expectedRestoreGeneration } = app.fence();
			const epoch = app.personaEpoch;
			const saved = await app.commands.storyVariablesSetV1(story.id, [{ key, valueJson: JSON.stringify(next) }], "scene", null, expectedVisibilityEpoch, expectedRestoreGeneration);
			if (epoch === app.personaEpoch) now = saved;
			app.touch();
		} catch (error) {
			showError(t("error.save"), error);
			await load();
		}
	}
	/** Numbers stay numbers. Everything else is words. */
	const typed = (text: string, was?: unknown) => (text.trim() !== "" && Number.isFinite(Number(text)) && typeof was !== "string" ? Number(text) : text);
	function add(e: SubmitEvent) {
		e.preventDefault();
		if (!name.trim()) return;
		void set(name.trim(), typed(value));
		name = value = "";
	}
</script>

{#snippet panels()}
	{#each now?.panels ?? [] as panel (panel.itemId)}
		<section aria-label={panel.name}>
			{#if !inline}<h2>{panel.name}</h2>{/if}
			<div class="panel"><Frame html={panel.html} title={panel.name} /></div>
		</section>
	{/each}
{/snippet}

{#if inline}
	{#if now?.panels.length || now?.variables.length}
		<div class="inline" role="group" aria-label={t("side.status")}>
			{#if now.panels.length}{@render panels()}
			{:else}<dl class="panel">{#each now.variables as variable (variable.key)}<div><dt>{variable.key}</dt><dd>{words(variable)}</dd></div>{/each}</dl>{/if}
		</div>
	{/if}
{:else}
	<Panel>
		{@render panels()}
		{#if now?.variables.length}
			<section aria-label={t("status.values")}>
				<h2>{t("status.values")}</h2>
				{#each now.variables as variable (variable.key)}
					{@const known = read(variable)}
					<div class="line">
						<span title={variable.key}>{variable.key}</span>
						{#if typeof known === "boolean"}
							<Switch label={variable.key} checked={known} onchange={on => set(variable.key, on)} />
						{:else}
							<input aria-label={variable.key} value={words(variable)} onchange={e => set(variable.key, typed(e.currentTarget.value, known))} />
						{/if}
						<IconButton icon="clock" label={t("status.history", { name: variable.key })} aria-expanded={traced === variable.key} onclick={() => (traced = traced === variable.key ? null : variable.key)} />
					</div>
					{#if traced === variable.key}<VariableSteps {story} name={variable.key} />{/if}
				{/each}
			</section>
		{:else if now && !now.panels.length}
			<EmptyState icon="status" title={t("status.none")} body={t("status.noneHelp")} />
		{/if}
		<section>
			<h2>{t("status.add")}</h2>
			<form onsubmit={add}>
				<input aria-label={t("status.name")} placeholder={t("status.name")} bind:value={name} /><input aria-label={t("status.value")} placeholder={t("status.value")} bind:value />
				<IconButton icon="plus" label={t("status.add")} type="submit" disabled={!name.trim()} />
			</form>
			<p class="note">{t("status.help")}</p>
		</section>
	</Panel>
{/if}

<style>
	/* Its own, because it also opens in a panel over the story. */
	section {
		display: flex;
		flex-direction: column;
		gap: var(--space-8);
	}
	h2 {
		color: var(--color-group, var(--color-text-soft));
		font: var(--text-group, var(--text-caption-medium));
	}
	input {
		width: 100%;
		min-width: 0;
		min-height: var(--height-property);
		padding: 0 var(--space-12);
		border-radius: var(--radius-control);
		background-color: var(--color-input);
		font: var(--text-body);
	}
	.inline {
		display: flex;
		flex-direction: column;
		gap: var(--space-8);
	}
	dl {
		display: grid;
		gap: var(--space-4);
		margin: 0;
		font: var(--text-body);
	}
	dl > div {
		display: flex;
		justify-content: space-between;
		gap: var(--space-12);
	}
	dt {
		color: var(--color-text-soft);
	}
	dd {
		margin: 0;
		overflow-wrap: anywhere;
		text-align: right;
	}
	.panel {
		padding: var(--space-12);
		border-radius: var(--radius-control);
		background-color: var(--color-card);
		--color-input: var(--color-input-card);
		--text-story: var(--text-body);
	}
	.line {
		display: grid;
		grid-template-columns: minmax(0, 1fr) minmax(0, 1.2fr) 2rem;
		align-items: center;
		gap: var(--space-4);
		font: var(--text-body);
	}
	.line > span {
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
	}
	form {
		display: grid;
		grid-template-columns: minmax(0, 1fr) minmax(0, 1fr) auto;
		align-items: center;
		gap: var(--space-4);
	}
</style>
