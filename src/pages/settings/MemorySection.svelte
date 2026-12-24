<script lang="ts">
	import { useApp } from "$/app/state.svelte";
	import { t } from "$/i18n/index.svelte";
	import Group from "./Group.svelte";
	import MemoryModelGroup from "./MemoryModelGroup.svelte";
	import PromptField from "./PromptField.svelte";
	import Section from "./Section.svelte";
	import Row from "./Row.svelte";
	import IconButton from "$/ui/IconButton.svelte";
	import Switch from "$/ui/Switch.svelte";

	const app = useApp();
	const FEWEST = 5;
	const MOST = 10;
	const recent = $derived(app.settings?.chapterRecent ?? 8);
	const keys = ["memoryQuery", "memoryExtract", "memoryCompress", "chapterSummary"] as const;
</script>

<Section title={t("settings.memory")} lead={t("settings.memoryLead")}>
	{#if app.settings}
		<Group>
			<Row label={t("settings.memorySummaries")} help={t("settings.memoryHelp")}><Switch label={t("settings.memorySummaries")} checked={app.settings.memorySummaries} onchange={memorySummaries => app.change({ memorySummaries })} /></Row>
			{#if app.settings.memorySummaries}
				<Row label={t("chapters.recent")} help={t("chapters.recentHelp", { count: String(recent) })}>
					<div class="steps" role="group" aria-label={t("chapters.recent")}>
						<IconButton icon="down" label={t("chapters.fewer")} disabled={recent <= FEWEST} onclick={() => app.change({ chapterRecent: recent - 1 })} />
						<output>{recent}</output>
						<IconButton icon="up" label={t("chapters.more")} disabled={recent >= MOST} onclick={() => app.change({ chapterRecent: recent + 1 })} />
					</div>
				</Row>
			{/if}
		</Group>
	{/if}
	{#if app.settings?.memorySummaries}<MemoryModelGroup />{/if}
	<Group title={t("prompts.title")}>
		{#each keys as name (name)}<PromptField {name} />{/each}
	</Group>
</Section>

<style>
	.steps {
		display: inline-flex;
		align-items: center;
		border-radius: var(--radius-sm);
		background: var(--field);
	}
	output {
		min-width: 1.5rem;
		font-variant-numeric: tabular-nums;
		text-align: center;
	}
	.steps :global(button:disabled) {
		opacity: 0.3;
	}
</style>
