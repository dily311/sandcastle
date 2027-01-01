<script lang="ts">
	import { untrack } from "svelte";
	import type { StoryRecordV1_Serialize as Story, StoryVariablesV1_Serialize as Variables, StoryVariableV1_Serialize as Variable } from "$/lib/bindings";
	import { t } from "$/i18n/index.svelte";
	import EmptyState from "$/ui/EmptyState.svelte";
	import Frame from "$/ui/Frame.svelte";
	import Icon from "$/ui/Icon.svelte";
	import IconButton from "$/ui/IconButton.svelte";
	import { showError } from "$/ui/notices.svelte";
	import Switch from "$/ui/Switch.svelte";
	import { parse } from "../people";
	import { useApp } from "../state.svelte";
	import Filters from "./Filters.svelte";
	import Panel from "./Panel.svelte";
	import VariableSteps from "./VariableSteps.svelte";
	import StatusGlyph from "../StatusGlyph.svelte";
	import type { StatusDisplay } from "../statusDisplays";

	/** Status panels and the values behind them. */
	/** `inline` only shows them, as a part of the story. */
	let { story, inline = false, currentOnly = false, displays }: { story: Story; inline?: boolean; displays?: StatusDisplay[]; /** A status button is a read-only view of the present. */ currentOnly?: boolean } = $props();
	const app = useApp();
	let now = $state.raw<Variables | null>(null);
	let name = $state("");
	let value = $state("");
	/** The value whose past is shown. */
	let traced = $state<string | null>(null);
	let tab = $state<"now" | "history">("now");
	let inlineHistory = $state(false);

	const stamp = $derived(`${story.id}:${app.changes}:${story.updatedAtMs}:${app.personaEpoch}`);
	let shown = untrack(() => `${story.id}:${app.personaEpoch}`);
	let loadReq = 0;
	$effect(() => {
		void stamp;
		const storyId = story.id;
		const epoch = app.personaEpoch;
		const context = `${storyId}:${epoch}`;
		untrack(() => {
			if (shown !== context) {
				shown = context;
				now = null;
				traced = null;
				inlineHistory = false;
			}
			void load(storyId, epoch);
		});
		return () => {
			loadReq++;
		};
	});
	async function load(storyId = story.id, epoch = app.personaEpoch) {
		const id = ++loadReq;
		try {
			const found = await app.commands.storyVariablesV1(storyId, null, "scene");
			if (id === loadReq && story.id === storyId && epoch === app.personaEpoch) now = found;
		} catch (error) {
			if (id === loadReq && story.id === storyId && epoch === app.personaEpoch) showError(t("error.load"), error);
		}
	}
	/** A game may keep some of its values out of sight. They are still listed where values are edited. */
	const secret = $derived(((parse(story.metaJson).game as { variables?: { key: string; show?: string }[] } | undefined)?.variables ?? []).filter(v => v.show === "hidden").map(v => v.key));
	const visiblePanels = $derived((now?.panels ?? []).filter(panel => !displays || displays.some(d => d.panelId === panel.itemId)));
	const listed = $derived((now?.variables ?? []).filter(v => !secret.includes(v.key)));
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
			const storyId = story.id;
			const epoch = app.personaEpoch;
			const saved = await app.commands.storyVariablesSetV1(storyId, [{ key, valueJson: JSON.stringify(next) }], "scene", null, expectedVisibilityEpoch, expectedRestoreGeneration);
			if (story.id === storyId && epoch === app.personaEpoch) now = saved;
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
	{#each visiblePanels as panel (panel.itemId)}
		{@const display = displays?.find(d => d.panelId === panel.itemId)}
		<section aria-label={panel.name}>
			{#if display}<h2 class="named"><StatusGlyph {display} />{panel.name}</h2>{:else if !inline}<h2>{panel.name}</h2>{/if}
			<div class="panel"><Frame html={panel.html} title={panel.name} mode="status-panel" /></div>
		</section>
	{/each}
{/snippet}

{#if inline || currentOnly}
	{#if now && (visiblePanels.length || (!displays && listed.length))}
		<div class="inline" role="group" aria-label={t("side.status")}>
			{#if visiblePanels.length}{@render panels()}
			{:else}<dl class="panel">{#each listed as variable (variable.key)}<div><dt>{variable.key}</dt><dd>{words(variable)}</dd></div>{/each}</dl>{/if}
			{#if !currentOnly}
				<div class="inline-actions">
					<button type="button" class="history-toggle sc-press" aria-expanded={inlineHistory} onclick={() => (inlineHistory = !inlineHistory)}>
						<Icon name="clock" small />
						<span>{inlineHistory ? t("status.hideHistory") : t("status.showHistory")}</span>
					</button>
				</div>
				{#if inlineHistory}
					<div class="panel">
						<VariableSteps {story} limit={15} />
					</div>
				{/if}
			{/if}
		</div>
	{:else if currentOnly && !inline && now}
		<EmptyState icon="status" title={t("status.none")} body={t("status.noneHelp")} />
	{/if}
{:else}
	<Panel>
		<Filters
			label={t("side.status")}
			value={tab}
			options={[
				{ value: "now", label: t("status.tabNow") },
				{ value: "history", label: t("status.tabHistory") },
			]}
			onchange={next => (tab = next)}
		/>
		{#if tab === "now"}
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
		{:else}
			<VariableSteps {story} />
		{/if}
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
	.named { display: flex; align-items: center; gap: var(--space-6); }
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
	.inline-actions {
		display: flex;
		justify-content: flex-end;
	}
	.history-toggle {
		display: inline-flex;
		align-items: center;
		gap: var(--space-6);
		min-height: var(--height-pill);
		padding: 0 var(--space-10);
		border-radius: var(--radius-control);
		color: var(--color-text-soft);
		font: var(--text-caption);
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
