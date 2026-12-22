<script lang="ts">
	import type { UtilityPromptsV1_Serialize as Prompts } from "$/lib/bindings";
	import { useApp } from "$/app/state.svelte";
	import { t } from "$/i18n/index.svelte";
	import Button from "$/ui/Button.svelte";
	import Dialog from "$/ui/Dialog.svelte";
	import GrowingText from "$/ui/GrowingText.svelte";
	import Group from "./Group.svelte";
	import Section from "./Section.svelte";

	const app = useApp();
	const groups: { title: "prompts.writing" | "prompts.narrators" | "prompts.memory" | "prompts.tools"; keys: (keyof Prompts)[] }[] = [
		{ title: "prompts.writing", keys: ["ghostwrite", "continueReply", "regenerateReply", "handoffRecap", "variables", "cards"] },
		{ title: "prompts.narrators", keys: ["narratorOmniscient", "narratorLimited", "narratorObserver", "narratorFirstPerson"] },
		{ title: "prompts.memory", keys: ["memoryExtract", "memoryCompress", "chapterSummary"] },
		{ title: "prompts.tools", keys: ["proactiveDm", "stickers", "translate", "imagePrompt"] },
	];
	let resetting = $state(false);
	async function reset() {
		resetting = false;
		await app.resetPrompts();
	}
</script>

<Section title={t("settings.prompts")} lead={t("settings.promptsLead")}>
	{#if app.settings}
		{#each groups as group (group.title)}
			<Group title={t(group.title)}>
				<div class="prompts">{#each group.keys as key (key)}{#key app.settings.utilityPrompts[key]}<GrowingText label={t(`prompts.${key}`)} value={app.settings.utilityPrompts[key]} onchange={text => app.savePrompt(key, text)} />{/key}{/each}</div>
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
	.prompts {
		display: flex;
		flex-direction: column;
		gap: var(--space-4);
		padding: var(--space-3) 0;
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
