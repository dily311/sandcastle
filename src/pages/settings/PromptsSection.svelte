<script lang="ts">
	import type { UtilityPromptsV1_Serialize as Prompts } from "$/lib/bindings";
	import { useApp } from "$/app/state.svelte";
	import { t } from "$/i18n/index.svelte";
	import Button from "$/ui/Button.svelte";
	import Dialog from "$/ui/Dialog.svelte";
	import Icon from "$/ui/Icon.svelte";
	import IconButton from "$/ui/IconButton.svelte";
	import Switch from "$/ui/Switch.svelte";
	import Group from "./Group.svelte";
	import Row from "./Row.svelte";
	import Section from "./Section.svelte";

	const app = useApp();
	const groups: { title: "prompts.writing" | "prompts.narrators" | "prompts.memory" | "prompts.tools"; keys: (keyof Prompts)[] }[] = [
		{ title: "prompts.writing", keys: ["ghostwrite", "continueReply", "regenerateReply", "handoffRecap", "variables", "cards", "aside"] },
		{ title: "prompts.narrators", keys: ["narratorOmniscient", "narratorLimited", "narratorObserver", "narratorFirstPerson"] },
		{ title: "prompts.memory", keys: ["memoryExtract", "memoryCompress", "chapterSummary"] },
		{ title: "prompts.tools", keys: ["proactiveDm", "routine", "call", "transfer", "stickers", "translate", "imagePrompt"] },
	];
	const FEWEST = 5;
	const MOST = 10;
	const recent = $derived(app.settings?.chapterRecent ?? 8);
	let resetting = $state(false);
	async function reset() {
		resetting = false;
		await app.resetPrompts();
	}
</script>

<Section title={t("settings.prompts")} lead={t("settings.promptsLead")}>
	{#if app.settings}
		<Group title={t("settings.sending")}>
			<Row label={t("settings.memory")} help={t("settings.memoryHelp")}><Switch label={t("settings.memory")} checked={app.settings.memorySummaries} onchange={memorySummaries => app.change({ memorySummaries })} /></Row>
			{#if app.settings.memorySummaries}
			<Row label={t("chapters.recent")} help={t("chapters.recentHelp", { count: String(recent) })}>
				<div class="steps" role="group" aria-label={t("chapters.recent")}>
					<IconButton icon="down" label={t("chapters.fewer")} disabled={recent <= FEWEST} onclick={() => app.change({ chapterRecent: recent - 1 })} />
					<output>{recent}</output>
					<IconButton icon="up" label={t("chapters.more")} disabled={recent >= MOST} onclick={() => app.change({ chapterRecent: recent + 1 })} />
				</div>
			</Row>
			{/if}
			<Row label={t("settings.storyCards")} help={t("settings.storyCardsHelp")}><Switch label={t("settings.storyCards")} checked={app.settings.storyCards} onchange={storyCards => app.change({ storyCards })} /></Row>
		</Group>
		{#each groups as group (group.title)}
			<Group title={t(group.title)}>
				{#each group.keys as key (key)}
					<details>
						<summary><Icon name="forward" small />{t(`prompts.${key}`)}</summary>
						<textarea rows="8" aria-label={t(`prompts.${key}`)} value={app.settings.utilityPrompts[key]} onchange={e => app.savePrompt(key, e.currentTarget.value)}></textarea>
					</details>
				{/each}
			</Group>
		{/each}
		<div><Button onclick={() => (resetting = true)}>{t("prompts.reset")}</Button></div>
	{/if}
</Section>
{#if resetting}
	<Dialog title={t("prompts.reset")} onclose={() => (resetting = false)}>
		<p>{t("prompts.resetBody")}</p>
		<div class="confirm"><Button onclick={() => (resetting = false)}>{t("common.cancel")}</Button><Button look="danger" onclick={reset}>{t("common.reset")}</Button></div>
	</Dialog>
{/if}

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
	.confirm {
		display: flex;
		justify-content: flex-end;
		gap: var(--space-2);
	}
	p {
		color: var(--text-secondary);
		font-size: var(--fs-secondary);
	}
</style>
