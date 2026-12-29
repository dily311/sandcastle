<script lang="ts">
	import { drop } from "$/app/drop";
	import { untrack } from "svelte";
	import type { BudgetSnapshotV1_Serialize as Budget, CacheDiagnosticV1_Serialize as Cache, CatalogModelV1_Serialize as CatalogModel, PromptPreviewV1 as Preview, StoryRecordV1_Serialize as Story } from "$/lib/bindings";
	import { explain } from "$/i18n/errors";
	import { language, t } from "$/i18n/index.svelte";
	import Button from "$/ui/Button.svelte";
	import Dialog from "$/ui/Dialog.svelte";
	import Icon from "$/ui/Icon.svelte";
	import IconButton from "$/ui/IconButton.svelte";
	import LoreWarnings from "$/ui/LoreWarnings.svelte";
	import { dollars } from "$/ui/money";
	import { useApp } from "../state.svelte";
	import Meter from "./Meter.svelte";
	import Panel from "./Panel.svelte";
	import PresetEditor from "./PresetEditor.svelte";
	import PresetSelect from "./PresetSelect.svelte";
	import { FIRST_WORDS, freshBlock } from "./presets";

	let { story }: { story: Story } = $props();
	const app = useApp();
	const { commands, library } = app;
	const preset = $derived(library.get(library.binding(story.id)?.presetId));
	const request = $derived(app.generationRequest(story.id));
	let preview = $state.raw<Preview | null>(null);
	let problem = $state("");
	let price = $state.raw<CatalogModel | null>(null);
	let caches = $state.raw<Cache[]>([]);
	let budget = $state.raw<Budget | null>(null);
	let reading = $state(false);
	/** How many replies the cache history goes back. */
	const REPLIES = 12;
	let asked = 0;

	/** Counts what the next reply would send. Nothing is sent. */
	async function measure() {
		const mine = ++asked;
		if (!request) return;
		try {
			const [seen, known, last, spent] = await Promise.all([
				commands.generatePreviewPromptV1({ ...request, requestId: crypto.randomUUID(), ...app.sealed() }),
				app.providers.price(request.profileId, request.modelOverride),
				app.transport.remote ? [] : commands.generateListCacheDiagnosticsV1(story.id, REPLIES),
				commands.providerGetBudgetV1(),
			]);
			if (mine !== asked) return;
			[preview, price, caches, budget] = [seen, known, last, spent];
			problem = "";
		} catch (error) {
			if (mine === asked) problem = explain(error);
		}
	}
	/** What the count depends on. */
	const stamp = $derived(JSON.stringify([request, story.updatedAtMs, story.cacheEpoch, preset?.updatedAtMs, app.tasks.snapshot?.tasks.filter(task => task.scopeKey === `story:${story.id}:scene`).map(task => task.status)]));
	$effect(() => {
		void stamp;
		untrack(() => void measure());
	});
	const today = $derived.by(() => {
		if (!budget) return null;
		const limit = budget.policy.dailyLimitMicrousd;
		return dollars(budget.dailySpentMicrousd, language()) + (limit === null ? "" : ` / ${dollars(limit, language())}`);
	});

	async function create() {
		const history = { ...freshBlock(t("preset.history")), identifier: "chatHistory", marker: true };
		const made = await library.add("preset", t("side.newPreset"), { prompts: [{ ...freshBlock(t("preset.main")), identifier: "main", content: FIRST_WORDS }, history], promptOrder: ["main", "chatHistory"], temperature: null, maxTokens: null, topP: null, topK: null });
		if (made) await library.bind(story.id, { presetId: made.id });
	}
	async function importPreset(given?: File[]) {
		const [made] = await library.importFile("preset", "global", null, given);
		if (made) await library.bind(story.id, { presetId: made.id });
	}
</script>

<Panel>
	<section>
		<h2>{t("side.context")}<IconButton icon="read" label={t("side.readPrompt")} disabled={!preview} onclick={() => (reading = true)} /></h2>
		{#if problem}<p class="note" role="alert">{problem}</p>
		{:else if !request}<p class="note">{t("story.noProvider")}</p>
		{:else if preview}<Meter {preview} {price} {caches} {today} preset={preset?.name ?? t("side.noPreset")} />
			<LoreWarnings {preview} />
		{:else}<p class="note" role="status">{t("start.waiting")}</p>{/if}
	</section>
	<section>
		<h2>{t("side.preset")}</h2>
		<PresetSelect {story} />
		{#if preset}
			<p class="note">{t("side.presetShared")}</p>
		{:else}
			<div class="actions" {@attach drop(".json", importPreset, { over: "[role=tabpanel]", one: true })}>
				<Button onclick={create}><Icon name="plus" small />{t("side.newPreset")}</Button>
				<Button onclick={() => importPreset()}>{t("side.fromFile")}</Button>
			</div>
		{/if}
	</section>
	{#if preset}{#key preset.id}<PresetEditor {preset} />{/key}{/if}
</Panel>

{#if reading && preview}
	<Dialog title={t("side.readPrompt")} onclose={() => (reading = false)}>
		<h3>{t("side.promptFixed")}</h3>
		<pre>{preview.zone1System}</pre>
		<h3>{t("side.promptHistory")}</h3>
		<p>{t("meter.messages", { count: String(preview.historyMessages) })}</p>
		<h3>{t("side.promptNow")}</h3>
		<pre>{preview.zone2DynamicSummary}</pre>
	</Dialog>
{/if}

<style>
	.actions {
		display: flex;
		flex-wrap: wrap;
		gap: var(--space-8);
	}
	h3 {
		font: var(--text-body-strong);
	}
	pre {
		max-height: 40vh;
		margin: 0;
		padding: var(--space-12);
		overflow-y: auto;
		border-radius: var(--radius-control);
		background: var(--color-sunken);
		font-family: inherit;
		font: var(--text-body);
		white-space: pre-wrap;
		user-select: text;
	}
	p {
		color: var(--color-text-soft);
		font: var(--text-body);
	}
</style>
