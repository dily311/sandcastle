<script lang="ts">
	import Fold from "./Fold.svelte";
	import { useApp } from "$/app/state.svelte";
	import { t } from "$/i18n/index.svelte";
	import Group from "./Group.svelte";
	import ModelField from "./ModelField.svelte";
	import PromptGroup from "./PromptGroup.svelte";
	import Row from "./Row.svelte";
	import IconButton from "$/ui/IconButton.svelte";
	import Picker from "$/ui/Picker.svelte";
	import Switch from "$/ui/Switch.svelte";

	/** How stories are remembered. */
	const app = useApp();
	const FEWEST = 5;
	const MOST = 10;
	const MIN_EVERY = 5;
	const MAX_EVERY = 200;
	const prompts = ["memoryQuery", "recall", "notes", "memoryExtract", "memoryCompress", "chapterSummary"] as const;
	const recent = $derived(app.settings?.chapterRecent ?? 8);
	const extractEvery = $derived(app.settings?.memoryExtractEvery ?? 30);
	/** Choosing a model is the consent to pay for it. Without one there is no memory. */
	const chosen = $derived(app.settings?.memoryModel);
	/** NovelAI wants a person to start every call. */
	const usable = $derived(app.providers.list.filter(p => p.providerKind !== "novelai"));
	const active = $derived(chosen && usable.some(p => p.id === chosen.profileId) ? chosen : null);
	const options = $derived([{ value: "", label: t("memoryModel.none") }, ...usable.map(p => ({ value: p.id, label: p.name, detail: p.defaultModel }))]);

	function changeEvery(e: Event & { currentTarget: HTMLInputElement }) {
		const parsed = Math.round(Number(e.currentTarget.value));
		const next = Number.isFinite(parsed) ? Math.min(MAX_EVERY, Math.max(MIN_EVERY, parsed)) : extractEvery;
		e.currentTarget.value = String(next);
		void app.change({ memoryExtractEvery: next });
	}
</script>

{#if app.settings}
	<Group title={t("settings.memory")}>
		<Row field label={t("memoryModel.title")} help={t("memoryModel.help")}><Picker label={t("memoryModel.title")} value={active?.profileId ?? ""} {options} onchange={profileId => app.change({ memoryModel: profileId ? { profileId, model: "" } : null })} /></Row>
		{#if active}
			<Row field label={t("providers.model")}><ModelField label={t("providers.model")} profile={app.providers.get(active.profileId)!} value={active.model} onchange={model => app.change({ memoryModel: { ...active, model } })} /></Row>
			<Row label={t("chapters.recent")} help={t("chapters.recentHelp", { count: String(recent) })}>
				<div class="steps" role="group" aria-label={t("chapters.recent")}>
					<IconButton icon="down" label={t("chapters.fewer")} disabled={recent <= FEWEST} onclick={() => app.change({ chapterRecent: recent - 1 })} />
					<output>{recent}</output>
					<IconButton icon="up" label={t("chapters.more")} disabled={recent >= MOST} onclick={() => app.change({ chapterRecent: recent + 1 })} />
				</div>
			</Row>
			<Row label={t("settings.memoryAutoExtract")} help={t("settings.memoryAutoExtractHelp")}><Switch label={t("settings.memoryAutoExtract")} checked={app.settings.memoryAutoExtract} onchange={memoryAutoExtract => app.change({ memoryAutoExtract })} /></Row>
			{#if app.settings.memoryAutoExtract}
				<Row label={t("settings.memoryExtractEvery")} help={t("settings.memoryExtractEveryHelp", { count: String(extractEvery) })}>
					<input class="count" type="number" min={MIN_EVERY} max={MAX_EVERY} step="1" aria-label={t("settings.memoryExtractEvery")} value={extractEvery} onchange={changeEvery} />
				</Row>
			{/if}
			<Fold title={t("settings.advancedOf", { name: t("settings.memory") })}><PromptGroup label={t("prompts.of.memory")} names={prompts} /></Fold>
		{/if}
	</Group>
{/if}

<style>
	.steps {
		display: inline-flex;
		align-items: center;
		border-radius: var(--radius-control);
		background: var(--color-input);
	}
	output {
		min-width: 1.5rem;
		font-variant-numeric: tabular-nums;
		text-align: center;
	}
	.steps :global(button:disabled) {
		opacity: var(--opacity-off);
	}
	.count {
		width: 5rem;
		height: var(--height-control);
		padding: 0 var(--space-12);
		border: 0;
		border-radius: var(--radius-control);
		background: var(--color-input);
		color: var(--color-text);
		font: var(--text-body);
		font-variant-numeric: tabular-nums;
		text-align: right;
	}
</style>
