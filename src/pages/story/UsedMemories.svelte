<script lang="ts">
	import type { EventRecordV1_Serialize as StoryEvent, StoryRecordV1_Serialize as Story, UsedMemoryRefV1 as Used } from "$/lib/bindings";
	import { useApp } from "$/app/state.svelte";
	import { t } from "$/i18n/index.svelte";
	import Button from "$/ui/Button.svelte";
	import Dialog from "$/ui/Dialog.svelte";
	import { showError } from "$/ui/notices.svelte";

	/** What a reply remembered while it was written. */
	let { story, event, onclose }: { story: Story; event: StoryEvent; onclose: () => void } = $props();
	const app = useApp();
	let used = $state.raw<Used[] | null>(null);
	$effect(() => {
		app.commands.memoryGetUsedForEventV1(story.id, event.seq).then(
			found => (used = found),
			error => showError(t("error.load"), error),
		);
	});
	const kinds: Record<string, string> = { short_term_note: t("memory.recent"), world_fact: t("memory.knowledge"), character_belief: t("memory.knowledge"), shared_belief: t("memory.knowledge"), character_memory: t("memory.feelings"), episode: t("memory.summaries"), arc: t("memory.summaries"), arc_block: t("memory.summaries") };
</script>

<Dialog title={t("entry.memories")} {onclose}>
	{#if used?.length}
		<ul>
			{#each used as memory (memory.position)}
				<li><span>{memory.label}</span><small>{[kinds[memory.memoryKind], memory.storyDate].filter(Boolean).join(" · ")}</small></li>
			{/each}
		</ul>
		<p>{t("entry.memoriesHelp")}</p>
		<Button onclick={() => (onclose(), app.openPanel("memory"))}>{t("entry.fixMemories")}</Button>
	{:else if used}
		<p>{t("entry.noMemories")}</p>
	{/if}
</Dialog>

<style>
	ul {
		display: flex;
		flex-direction: column;
		gap: var(--space-2);
		max-height: 50vh;
		margin: 0;
		padding: 0;
		overflow-y: auto;
		list-style: none;
	}
	li {
		display: flex;
		flex-direction: column;
		padding: var(--space-2) var(--space-3);
		border-radius: var(--radius-sm);
		background: var(--bg-sunken);
		font-size: var(--fs-secondary);
	}
	small,
	p {
		color: var(--text-secondary);
		font-size: var(--fs-caption);
	}
</style>
