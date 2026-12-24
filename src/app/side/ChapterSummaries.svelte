<script lang="ts">
	import type { StoryRecordV1_Serialize as Story } from "$/lib/bindings";
	import { t } from "$/i18n/index.svelte";
	import Button from "$/ui/Button.svelte";
	import { showError } from "$/ui/notices.svelte";
	import Switch from "$/ui/Switch.svelte";
	import { chapterNotesOf } from "../people";
	import { useApp } from "../state.svelte";
	import { createChronicle } from "./chronicle.svelte";

	/** What each chapter came to. A finished chapter is sent as its summary. */
	let { story }: { story: Story } = $props();
	const app = useApp();
	const chronicle = createChronicle(app, () => story);
	const summaries = $derived(chapterNotesOf(story).summaries);
	const choice = $derived(app.generation(story.id));
	let editing = $state<string | null>(null);
	/** The chapter that is read in full, with what can be done about it. */
	let open = $state<string | null>(null);
	let draft = $state("");
	/** The chapter whose summary is being written by the model. */
	let asking = $state<string | null>(null);

	function save(seq: string, change: Partial<{ text: string; off: boolean }>) {
		const notes = chapterNotesOf(story);
		return app.patchStoryMeta(story.id, { chapters: { ...notes, summaries: { ...notes.summaries, [seq]: { ...(notes.summaries[seq] ?? { text: "", off: false }), ...change } } } });
	}
	function edit(seq: string) {
		draft = summaries[seq]?.text ?? "";
		editing = seq;
	}
	async function ask(seq: string) {
		if (!choice || asking) return;
		asking = seq;
		try {
			const text = await app.commands.chapterSummarizeV1(story.id, seq, choice.profile.id, choice.model);
			// Read before it is kept, unless the person went on to something else.
			if (editing === null || editing === seq) {
				draft = text;
				editing = seq;
			} else await save(seq, { text });
		} catch (error) {
			showError(t("chapters.askFailed"), error);
		}
		asking = null;
	}
</script>

{#if chronicle.sections.length}
	<details open>
		<summary>{t("chapters.summaries")} <small>{chronicle.sections.filter(s => summaries[s.seq]?.text).length}/{chronicle.sections.length}</small></summary>
		<div class="list" role="group" aria-label={t("chapters.summaries")}>
		{#each chronicle.sections as section, i (section.seq)}
			{@const summary = summaries[section.seq]}
			{@const full = open === section.seq || editing === section.seq}
			{@const name = section.title || t("chapters.opening")}
			<article aria-label={name}>
				<div class="head">
					<button type="button" aria-expanded={full} onclick={() => (open = full ? null : section.seq)}><span class="number">{i + 1}</span><b>{name}</b></button>
					{#if summary?.text && editing !== section.seq}<Switch label={t("chapters.useOf", { name })} checked={!summary.off} onchange={on => save(section.seq, { off: !on })} />{/if}
				</div>
				{#if editing === section.seq}
					<textarea bind:value={draft} rows="5" aria-label={t("chapters.summary")} placeholder={t("chapters.summaryPlaceholder")}></textarea>
				{:else if summary?.text}
					<p class:off={summary.off} class:brief={!full}>{summary.text}</p>
					{#if full && !summary.off && !section.finished}<p class="note">{t("chapters.later")}</p>{/if}
				{/if}
				{#if full}<div class="actions">
					{#if editing === section.seq}
						<Button look="primary" onclick={() => (void save(section.seq, { text: draft.trim() }), (editing = null))}>{t("common.save")}</Button>
						<Button look="text" onclick={() => (editing = null)}>{t("common.cancel")}</Button>
					{:else}
						<Button onclick={() => edit(section.seq)}>{t(summary?.text ? "chapters.edit" : "chapters.write")}</Button>
					{/if}
					{#if choice && section.entries.length}<Button disabled={asking !== null} onclick={() => ask(section.seq)}>{t(asking === section.seq ? "chapters.asking" : "chapters.ask")}</Button>{/if}
				</div>{/if}
			</article>
		{/each}
		</div>
	</details>
{/if}

<style>
	.list {
		display: flex;
		flex-direction: column;
		gap: 0.125rem;
	}
	summary {
		margin-bottom: var(--space-2);
		color: var(--text-secondary);
		font-size: var(--fs-caption);
		font-weight: var(--fw-bold);
		cursor: pointer;
	}
	summary small {
		font-weight: var(--fw-regular);
	}
	.head button:first-child {
		display: flex;
		flex: 1;
		align-items: center;
		gap: var(--space-2);
		min-width: 0;
		padding: 0;
		border: 0;
		background: transparent;
		text-align: left;
	}
	.brief {
		display: -webkit-box;
		overflow: hidden;
		-webkit-box-orient: vertical;
		-webkit-line-clamp: 2;
		line-clamp: 2;
	}
	article {
		display: flex;
		flex-direction: column;
		gap: var(--space-2);
		padding: var(--space-2) var(--space-3);
		border-radius: var(--radius-sm);
		background: var(--bg-main);
		font-size: var(--fs-secondary);
	}
	.head {
		display: flex;
		align-items: center;
		gap: var(--space-2);
	}
	b {
		flex: 1;
		min-width: 0;
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
	}
	.number {
		display: grid;
		flex-shrink: 0;
		place-items: center;
		width: 1.25rem;
		height: 1.25rem;
		border-radius: 0.375rem;
		background: var(--bg-active);
		font-size: var(--fs-caption);
	}
	p {
		overflow-wrap: anywhere;
		white-space: pre-line;
		user-select: text;
	}
	.off {
		opacity: 0.55;
	}
	textarea {
		background: var(--bg-sunken);
	}
	.actions {
		display: flex;
		flex-wrap: wrap;
		gap: var(--space-2);
	}
</style>
