<script lang="ts">
	import type { StoryRecordV1_Serialize as Story } from "$/lib/bindings";
	import { t } from "$/i18n/index.svelte";
	import Button from "$/ui/Button.svelte";
	import { showError } from "$/ui/notices.svelte";
	import Switch from "$/ui/Switch.svelte";
	import Select from "$/ui/Select.svelte";
	import { chapterNotesOf, type ChapterSummary } from "../people";
	import { useApp } from "../state.svelte";
	import { chapterName } from "./chapters";
	import { createOutline } from "./outline.svelte";

	/** What each chapter came to. A finished chapter is sent as its summary. */
	let { story }: { story: Story } = $props();
	const app = useApp();
	const outline = createOutline(app, () => story);
	const summaries = $derived(chapterNotesOf(story).summaries);
	const choice = $derived(app.generation(story.id));
	const originals = $derived([{ value: "", label: t("chapters.recentDefault", { count: String(app.settings?.chapterRecent ?? 8) }) }, ...[5, 6, 7, 8, 9, 10].map(n => ({ value: String(n), label: String(n) }))]);
	let editing = $state<string | null>(null);
	/** The chapter that is read in full, with what can be done about it. */
	let open = $state<string | null>(null);
	let draft = $state("");
	/** The chapter whose summary is being written by the model. */
	let asking = $state<string | null>(null);

	function save(seq: string, change: Partial<ChapterSummary>) {
		const notes = chapterNotesOf(app.story(story.id) ?? story);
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

{#if outline.chapters.length}
		<div class="list" role="group" aria-label={t("chapters.summaries")}>
		{#each outline.chapters as section, i (section.seq)}
			{@const summary = summaries[section.seq]}
			{@const full = open === section.seq || editing === section.seq}
			{@const name = chapterName(story, section)}
			<article aria-label={name}>
				<div class="head">
					<button type="button" aria-expanded={full} onclick={() => (open = full ? null : section.seq)}><span class="number">{i + 1}</span><b>{name}</b></button>
					{#if summary?.text && editing !== section.seq}<Switch label={t("chapters.useOf", { name })} checked={!summary.off} onchange={on => save(section.seq, { off: !on })} />{/if}
				</div>
				{#if editing === section.seq}
					<textarea bind:value={draft} rows="5" aria-label={t("chapters.summary")} placeholder={t("chapters.summaryPlaceholder")}></textarea>
				{:else if summary?.text}
					<p class:off={summary.off} class:brief={!full}>{summary.text}</p>
					{#if full && !summary.off && i === outline.chapters.length - 1}<p class="note">{t("chapters.later")}</p>{/if}
				{/if}
				{#if full && summary?.text.trim() && editing !== section.seq}
					{#if summary.off}
						<p class="note">{t("chapters.originalsOff")}</p>
					{:else}
						<div class="recent">
							<span>{t("chapters.originalsWithSummary")}</span>
							<Select label={t("chapters.originalsWithSummary")} value={summary.recent === undefined ? "" : String(summary.recent)} options={originals} onchange={value => save(section.seq, { recent: value ? Number(value) : undefined })} />
						</div>
					{/if}
				{/if}
				{#if full}<div class="actions">
					{#if editing === section.seq}
						<Button look="primary" onclick={() => (void save(section.seq, { text: draft.trim() }), (editing = null))}>{t("common.save")}</Button>
						<Button onclick={() => (editing = null)}>{t("common.cancel")}</Button>
					{:else}
						<Button onclick={() => edit(section.seq)}>{t(summary?.text ? "chapters.edit" : "chapters.write")}</Button>
					{/if}
					{#if choice && section.entries}<Button disabled={asking !== null} onclick={() => ask(section.seq)}>{t(asking === section.seq ? "chapters.asking" : "chapters.ask")}</Button>{/if}
				</div>{/if}
			</article>
		{/each}
		</div>
{/if}

<style>
	.list {
		display: flex;
		flex-direction: column;
		gap: var(--space-6);
	}
	.head button:first-child {
		display: flex;
		flex: 1;
		align-items: center;
		gap: var(--space-8);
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
		gap: var(--space-8);
		padding: var(--space-8) var(--space-12);
		border-radius: var(--radius-control);
		background-color: var(--color-card);
		--color-input: var(--color-input-card);
		font: var(--text-body);
	}
	.head {
		display: flex;
		align-items: center;
		gap: var(--space-8);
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
		border-radius: var(--radius-small);
		background: var(--color-scope-global);
		color: var(--color-on-scope-global);
		font: var(--text-caption);
	}
	p {
		overflow-wrap: anywhere;
		white-space: pre-line;
		user-select: text;
	}
	.off {
		opacity: var(--opacity-off);
	}
	textarea {
		background: var(--color-input-card);
	}
	.recent {
		display: flex;
		flex-wrap: wrap;
		align-items: center;
		justify-content: space-between;
		gap: var(--space-8);
		font: var(--text-caption);
	}
	.actions {
		display: flex;
		flex-wrap: wrap;
		gap: var(--space-8);
	}
</style>
