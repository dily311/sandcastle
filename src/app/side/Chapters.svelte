<script lang="ts">
	import type { StoryRecordV1_Serialize as Story } from "$/lib/bindings";
	import { language, t } from "$/i18n/index.svelte";
	import Button from "$/ui/Button.svelte";
	import Dialog from "$/ui/Dialog.svelte";
	import Icon from "$/ui/Icon.svelte";
	import IconButton from "$/ui/IconButton.svelte";
	import Menu, { type MenuItem } from "$/ui/Menu.svelte";
	import { showError } from "$/ui/notices.svelte";
	import Picker from "$/ui/Picker.svelte";
	import Picture from "$/ui/Picture.svelte";
	import Switch from "$/ui/Switch.svelte";
	import TextField from "$/ui/TextField.svelte";
	import { moment as when } from "$/ui/time";
	import { chapterNotesOf } from "../people";
	import { useApp } from "../state.svelte";
	import { createChronicle } from "./chronicle.svelte";
	import type { Section } from "./moments";
	import Panel from "./Panel.svelte";

	let { story }: { story: Story } = $props();
	const app = useApp();
	const chronicle = createChronicle(app, () => story);
	const notes = $derived(chapterNotesOf(story));
	/** The latest chapter is open until another one is picked. */
	let picked = $state<string | null | undefined>(undefined);
	const open = $derived(picked === undefined ? chronicle.sections.at(-1)?.seq : picked);
	let editing = $state<string | null>(null);
	let draft = $state("");
	let dialog = $state<{ rename: string | null } | null>(null);
	let title = $state("");
	/** The entry a new chapter follows. */
	let after = $state("");

	const name = (section: Section) => section.title || t("chapters.opening");
	const save = (change: Partial<typeof notes>) => app.patchStoryMeta(story.id, { chapters: { ...notes, ...change } });
	const summarize = (seq: string, change: Partial<{ text: string; off: boolean }>) => save({ summaries: { ...notes.summaries, [seq]: { ...(notes.summaries[seq] ?? { text: "", off: false }), ...change } } });
	const without = <T,>(all: Record<string, T>, seq: string) => Object.fromEntries(Object.entries(all).filter(([key]) => key !== seq));

	async function write(work: () => Promise<unknown>) {
		try {
			await work();
		} catch (error) {
			showError(t("error.save"), error);
		}
		app.touch();
	}
	const { commands } = app;
	/** A chapter can start at any moment, or with what comes next. */
	const places = $derived([{ value: "", label: t("chapters.next") }, ...chronicle.moments.toReversed().map(m => ({ value: m.after, label: m.title, detail: when(m.from, language()) }))]);
	function ask(rename: Section | null) {
		title = rename?.title ?? t("chapters.numbered", { count: String(chronicle.sections.length + 1) });
		after = "";
		dialog = { rename: rename?.seq ?? null };
	}
	function submit(e: SubmitEvent) {
		e.preventDefault();
		if (!title.trim() || !dialog) return;
		const { rename } = dialog;
		const last = chronicle.events.at(-1)?.seq ?? "0";
		const audienceIds = [...new Set([story.personaId, ...app.castOf(story.id)].filter(id => id !== null))];
		dialog = null;
		picked = undefined;
		void write(() => (rename ? commands.chapterRenameV1({ storyId: story.id, chapterSeq: rename, newTitle: title.trim() }) : commands.chapterSplitV1({ storyId: story.id, afterSeq: after || last, title: title.trim(), audienceIds })));
	}
	async function remove(section: Section) {
		await write(() => commands.chapterDeleteV1({ storyId: story.id, chapterSeq: section.seq }));
		await save({ summaries: without(notes.summaries, section.seq), banners: without(notes.banners, section.seq) });
	}
	const menu = (section: Section): MenuItem[] => [
		...(section.seq === "0" ? [] : [{ label: t("stories.rename"), icon: "edit" as const, run: () => ask(section) }]),
		...(notes.banners[section.seq] ? [{ label: t("chapters.noBanner"), icon: "image" as const, run: () => save({ banners: without(notes.banners, section.seq) }) }] : []),
		...(section.seq === "0" ? [] : [{ label: t("chapters.remove"), icon: "trash" as const, danger: true, run: () => remove(section) }]),
	];
</script>

<Panel>
	<div class="recent">
		<div>
			<b>{t("chapters.recent")}</b>
			<span role="group" aria-label={t("chapters.recent")}>
				<IconButton icon="down" label={t("chapters.fewer")} disabled={notes.recent <= 5} onclick={() => save({ recent: notes.recent - 1 })} />
				<output>{notes.recent}</output>
				<IconButton icon="up" label={t("chapters.more")} disabled={notes.recent >= 10} onclick={() => save({ recent: notes.recent + 1 })} />
			</span>
		</div>
		<p class="note">{t("chapters.recentHelp", { count: String(notes.recent) })}</p>
	</div>

	<div class="list">
		{#each chronicle.sections as section, i (section.seq)}
			{@const summary = notes.summaries[section.seq]}
			{@const first = section.moments[0]}
			<article class:open={open === section.seq} aria-label={name(section)}>
				<div class="head">
					<button type="button" aria-expanded={open === section.seq} onclick={() => (picked = open === section.seq ? null : section.seq)}>
						<Icon name="forward" small /><span class="number">{i + 1}</span><span class="name">{name(section)}</span>
						{#if summary?.text}<span class="tag" class:off={summary.off}>{t("chapters.summary")}</span>{/if}
					</button>
					{#if menu(section).length}<Menu label={t("chapters.menu", { name: name(section) })} items={menu(section)} />{/if}
				</div>
				{#if open === section.seq}
					<div class="body">
						{#if notes.banners[section.seq]}<div class="banner"><Picture sha256={notes.banners[section.seq]} /></div>{/if}
						{#if first}<p class="note time"><Icon name="clock" small />{when(first.from, language())} – {when(section.moments.at(-1)!.to, language())}</p>{/if}
						{#if editing === section.seq}
							<textarea bind:value={draft} rows="5" aria-label={t("chapters.summary")} placeholder={t("chapters.summaryPlaceholder")}></textarea>
							<div class="actions">
								<Button look="primary" onclick={() => (void summarize(section.seq, { text: draft.trim() }), (editing = null))}>{t("common.save")}</Button>
								<Button onclick={() => (editing = null)}>{t("common.cancel")}</Button>
							</div>
						{:else}
							<div class="summary">
								<p class:note={!summary?.text}>{summary?.text || t("chapters.noSummary")}</p>
								<div class="actions">
									<Button onclick={() => ((draft = summary?.text ?? ""), (editing = section.seq))}><Icon name="edit" small />{t(summary?.text ? "chapters.edit" : "chapters.write")}</Button>
									{#if summary?.text}<span class="use"><span aria-hidden="true">{t("chapters.use")}</span><Switch label={t("chapters.use")} checked={!summary.off} onchange={on => summarize(section.seq, { off: !on })} /></span>{/if}
								</div>
								{#if summary?.text && !summary.off && !section.finished}<p class="note">{t("chapters.later")}</p>{/if}
							</div>
						{/if}
						{#each section.moments as moment (moment.seq)}
							<button type="button" class="moment" title={t("moment.open")} onclick={() => app.show(story.id, moment.seq)}><Icon name={moment.channel === "scene" ? "stories" : "phone"} small /><span>{moment.title}</span></button>
						{:else}
							<p class="note">{t("chapters.empty")}</p>
						{/each}
					</div>
				{/if}
			</article>
		{:else}
			{#if chronicle.loaded}<p class="note">{t("story.empty")}</p>{/if}
		{/each}
	</div>
	<Button disabled={!chronicle.events.length} onclick={() => ask(null)}><Icon name="plus" small />{t("chapters.new")}</Button>
</Panel>

{#if dialog}
	<Dialog title={t(dialog.rename ? "stories.rename" : "chapters.new")} onclose={() => (dialog = null)}>
		<form onsubmit={submit}>
			<TextField label={t("chapters.title")} bind:value={title} />
			{#if !dialog.rename}
				<div><span class="label">{t("chapters.start")}</span><Picker label={t("chapters.start")} value={after} options={places} onchange={value => (after = value)} /></div>
			{/if}
			<Button look="primary" type="submit" disabled={!title.trim()}>{t("common.save")}</Button>
		</form>
	</Dialog>
{/if}

<style>
	.recent,
	.list,
	.body,
	.summary,
	form {
		display: flex;
		flex-direction: column;
		gap: var(--space-2);
	}
	form {
		gap: var(--space-4);
	}
	.label {
		display: block;
		margin-bottom: var(--space-1);
		font-size: var(--fs-secondary);
		font-weight: var(--fw-medium);
	}
	.recent > div {
		display: flex;
		align-items: center;
		justify-content: space-between;
		gap: var(--space-2);
		font-size: var(--fs-secondary);
	}
	.recent span {
		display: inline-flex;
		flex-shrink: 0;
		align-items: center;
		border-radius: var(--radius-sm);
		background: var(--bg-main);
	}
	output {
		min-width: 1.5rem;
		font-variant-numeric: tabular-nums;
		text-align: center;
	}
	article {
		border-radius: var(--radius-sm);
	}
	.open {
		background: var(--bg-main);
	}
	.head {
		display: flex;
		align-items: center;
	}
	.head > button {
		display: flex;
		flex: 1;
		align-items: center;
		gap: var(--space-2);
		min-width: 0;
		min-height: 2.5rem;
		padding: 0 var(--space-2);
		border: 0;
		border-radius: var(--radius-sm);
		background: transparent;
		text-align: left;
	}
	.head > button:hover,
	.moment:hover {
		background: var(--bg-hover);
	}
	.head > button > :global(svg) {
		flex-shrink: 0;
		color: var(--text-secondary);
	}
	.open .head > button > :global(svg) {
		transform: rotate(90deg);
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
	.name {
		flex: 1;
		overflow: hidden;
		font-size: var(--fs-secondary);
		font-weight: var(--fw-bold);
		text-overflow: ellipsis;
		white-space: nowrap;
	}
	.tag {
		padding: 0.0625rem 0.375rem;
		border-radius: 0.375rem;
		background: var(--accent-soft);
		font-size: var(--fs-caption);
	}
	.off {
		background: var(--bg-active);
		color: var(--text-secondary);
	}
	.body {
		padding: 0 var(--space-3) var(--space-3);
	}
	.body textarea {
		background: var(--bg-sunken);
	}
	.banner :global(img) {
		width: 100%;
		height: 5rem;
		border-radius: var(--radius-sm);
		object-fit: cover;
	}
	.time {
		display: flex;
		align-items: center;
		gap: 0.375rem;
	}
	.summary {
		font-size: var(--fs-secondary);
		white-space: pre-line;
	}
	.actions,
	.use {
		display: flex;
		align-items: center;
		gap: var(--space-2);
	}
	.use {
		margin-left: auto;
		font-size: var(--fs-caption);
	}
	.moment {
		display: flex;
		align-items: center;
		gap: var(--space-2);
		min-height: 2rem;
		padding: 0 var(--space-2);
		border: 0;
		border-radius: 0.375rem;
		background: transparent;
		color: var(--text-secondary);
		font-size: var(--fs-secondary);
		text-align: left;
	}
	.moment :global(svg) {
		flex-shrink: 0;
	}
	.moment span {
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
	}
</style>
