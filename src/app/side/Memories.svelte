<script lang="ts">
	import { untrack } from "svelte";
	import type { MemoryMutationActionV1 as Change, StoryRecordV1_Serialize as Story, UsedMemoryRefV1 as Used } from "$/lib/bindings";
	import { explain } from "$/i18n/errors";
	import { t } from "$/i18n/index.svelte";
	import Button from "$/ui/Button.svelte";
	import Dialog from "$/ui/Dialog.svelte";
	import EmptyState from "$/ui/EmptyState.svelte";
	import Hint from "$/ui/Hint.svelte";
	import IconButton from "$/ui/IconButton.svelte";
	import Icon from "$/ui/Icon.svelte";
	import Menu from "$/ui/Menu.svelte";
	import { showError } from "$/ui/notices.svelte";
	import OptionsPanel, { type Setting } from "$/ui/OptionsPanel.svelte";
	import TextField from "$/ui/TextField.svelte";
	import { useApp } from "../state.svelte";
	import ChapterSummaries from "./ChapterSummaries.svelte";
	import { isEntry } from "./moments";
	import { memoriesOf, type Memory } from "./memories";
	import Panel from "./Panel.svelte";
	import People from "./People.svelte";

	/** `rooms` are the channels of the own phone, which has no scene. */
	let { story, rooms }: { story: Story; rooms?: string[] } = $props();
	const app = useApp();
	const { commands, tasks } = app;
	let viewer = $state("");
	let hidden = $state(false);
	let all = $state.raw<Memory[]>([]);
	let used = $state.raw<Used[]>([]);
	/** The card that is read in full. */
	let open = $state<string | null>(null);
	/** Cards drawn before "more" is pressed. */
	const PAGE = 20;
	let most = $state(PAGE);
	/** How many entries came after the last one that was gathered. */
	let waiting = $state<{ count: number; more: boolean } | null>(null);
	let loaded = $state(false);
	let editing = $state.raw<Memory | null>(null);
	let draft = $state("");
	let asked = 0;

	const people = $derived([story.personaId, ...app.castOf(story.id)].flatMap(id => app.person(id) ?? []));
	const SCENE = "scene";
	const channels = $derived(rooms ?? [SCENE]);
	/** The first channel that has something new. */
	let next = $state<string | null>(null);
	const choice = $derived(app.memoryChoice(story.id));
	const request = $derived(app.generationRequest(story.id));
	const work = $derived(
		tasks.snapshot?.tasks.filter(task => task.taskType === "memory_extract_v1" && channels.some(c => task.scopeKey === `story:${story.id}:${c}`)).reduce<NonNullable<typeof tasks.snapshot>["tasks"][number] | undefined>((a, b) => (!a || BigInt(b.createdAtMs) > BigInt(a.createdAtMs) ? b : a), undefined),
	);
	const working = $derived(work?.status === "pending" || work?.status === "running");
	const joining = $derived(tasks.snapshot?.tasks.some(task => task.taskType === "memory_compress_v1" && task.scopeKey === `story:${story.id}:${SCENE}` && (task.status === "pending" || task.status === "running")) ?? false);
	const stamp = $derived(JSON.stringify([app.changes, story.updatedAtMs, work?.id, work?.status, joining, viewer, hidden, channels, people.map(p => p.id)]));
	$effect(() => {
		void stamp;
		untrack(() => void load());
	});
	async function load() {
		const mine = ++asked;
		const list = (viewerIds: string[] | null) => commands.memoryListV1({ storyId: story.id, viewerIds, groupSecretFilter: false, includeInactive: hidden });
		try {
			const [snapshot, known, rest, recall] = await Promise.all([
				list(viewer ? [viewer] : null),
				Promise.all(people.map(async ({ id }) => ({ person: id, snapshot: await list([id]), summaries: await commands.memoryListSummariesV1(story.id, [id], hidden) }))),
				Promise.all(
					channels.map(async channel => {
						const { lastExtractedSeq } = await commands.memoryGetWatermarkV1(story.id, channel);
						const { events, hasMore } = await commands.storyTimelinePageV1({ storyId: story.id, channel, afterSeq: lastExtractedSeq, limit: 100 });
						return { channel, count: events.filter(isEntry).length, more: hasMore };
					}),
				),
				!rooms && request && !request.narrator ? commands.memoryRecallPreviewV1({ storyId: story.id, channel: SCENE, speakerIds: request.speakerIds, audienceIds: request.audienceIds, groupSecretFilter: request.groupSecretFilter, profileId: request.profileId }) : null,
			]);
			if (mine !== asked) return;
			all = memoriesOf(snapshot, known).filter(m => !viewer || m.who.includes(viewer));
			waiting = { count: rest.reduce((sum, x) => sum + x.count, 0), more: rest.some(x => x.more) };
			next = rest.find(x => x.count)?.channel ?? null;
			used = recall?.usedMemories ?? [];
			loaded = true;
		} catch (error) {
			if (mine === asked) showError(t("error.load"), error);
		}
	}
	/** What matters most comes first. */
	const inOrder = $derived(all.toSorted((a, b) => Number(b.pinned) - Number(a.pinned)));
	const summaries = $derived(inOrder.filter(m => m.group === "summaries"));
	const facts = $derived(inOrder.filter(m => m.group !== "summaries"));
	const recalled = $derived(new Set(used.map(u => u.memoryId)));
	/** People may know a thing differently, or not at all. */
	const unaware = (m: Memory) => (viewer || m.group !== "knowledge" ? [] : people.filter(p => !all.some(one => one.topic === m.topic && one.who.includes(p.id))));
	/** Beliefs and feelings are one person's. */
	const ownerOf = (m: Memory) => (m.kind === "character_belief" || m.kind === "character_memory" ? app.person(m.who[0])?.name : undefined);
	let mapped = $state(false);
	const settings = $derived<Setting[]>([
		{ id: "viewer", label: t("memory.viewer"), choices: [{ label: t("memory.everyone"), checked: !viewer, pick: () => (viewer = "") }, ...people.map(p => ({ label: p.name, checked: viewer === p.id, pick: () => (viewer = p.id) }))] },
		{ id: "hidden", label: t("memory.showForgotten"), choices: [false, true].map(on => ({ label: t(on ? "memory.show" : "memory.hide"), checked: hidden === on, pick: () => (hidden = on) })) },
	]);

	async function change(memory: Memory, action: Change) {
		try {
			await commands.memoryMutateItemV1({ storyId: story.id, kind: memory.kind, itemId: memory.id, action });
		} catch (error) {
			showError(t("error.save"), error);
		}
		await load();
	}
	function submit(e: SubmitEvent) {
		e.preventDefault();
		const memory = editing;
		editing = null;
		if (memory && draft.trim() && draft.trim() !== memory.editable) void change(memory, { action: "edit", text: draft.trim() });
	}
	let starting = $state(false);
	/** Summaries that no longer one covers yet. Enough of them can become one. */
	const FEWEST = 4;
	const loose = $derived(all.filter(m => m.kind === "episode" && !m.hidden && !m.over));
	async function join() {
		if (!choice || joining) return;
		try {
			const { episodes } = await commands.memoryListSummariesV1(story.id, [app.readerOf(story.id) ?? ""], false);
			const seqs = episodes.flatMap(e => [BigInt(e.startSeq), BigInt(e.endSeq)]);
			if (!seqs.length) return;
			const [startSeq, endSeq] = [seqs.reduce((a, b) => (a < b ? a : b)), seqs.reduce((a, b) => (a > b ? a : b))].map(String);
			await commands.memoryCompressStartV1({ requestId: crypto.randomUUID(), storyId: story.id, channel: SCENE, tier: 2, startSeq, endSeq, profileId: choice.profile.id, modelOverride: choice.model });
			await tasks.resync();
		} catch (error) {
			showError(t("error.send"), error);
		}
	}
	async function remember() {
		const channel = next ?? channels[0];
		if (!choice || !channel || starting || working) return;
		starting = true;
		try {
			await commands.memoryExtractStartV1({ requestId: crypto.randomUUID(), storyId: story.id, channel, profileId: choice.profile.id, modelOverride: choice.model, includeEpisode: true });
			await tasks.resync();
		} catch (error) {
			showError(t("error.send"), error);
		} finally {
			starting = false;
		}
	}
</script>

{#snippet card(memory: Memory)}
	{@const full = open === `${memory.kind}:${memory.id}`}
	<li class:faded={memory.hidden || memory.over}>
		<button type="button" aria-expanded={full} onclick={() => (open = full ? null : `${memory.kind}:${memory.id}`)}>
			{#if memory.pinned}<Icon name="pin" small />{/if}
			<span class="text" class:full>{#if memory.title}<b>{memory.title}</b>{" · "}{:else if ownerOf(memory)}<small>{ownerOf(memory)}</small>{" "}{/if}{memory.text}</span>
		</button>
		<Menu
			label={t("memory.menu", { text: memory.title || memory.text })}
			items={[
				...(!rooms && BigInt(memory.seq) > 0n ? [{ label: t("moment.open"), icon: "stories" as const, run: () => app.show(story.id, memory.seq) }] : []),
				{ label: t(memory.pinned ? "memory.unpin" : "memory.pin"), icon: "pin", run: () => change(memory, { action: memory.pinned ? "unpin" : "pin" }) },
				{ label: t("memory.edit"), icon: "edit", run: () => ((draft = memory.editable), (editing = memory)) },
				{ label: t(memory.hidden ? "memory.restore" : "memory.forget"), icon: memory.hidden ? "undo" : "trash", danger: !memory.hidden, separated: true, run: () => change(memory, { action: memory.hidden ? "unsuppress" : "suppress" }) },
			]}
		/>
		{#if full}
			<div class="more">
				{#if memory.detail && memory.detail !== memory.text}<p>{memory.detail}</p>{/if}
				<People ids={memory.who} />
				{#if unaware(memory).length}<p>{t("memory.unaware", { names: unaware(memory).map(p => p.name).join(", ") })}</p>{/if}
				<p>{[t(`memory.${memory.group}`), memory.date, memory.hidden ? t("memory.forgotten") : memory.over && t("memory.over"), recalled.has(memory.id) && t("memory.next")].filter(Boolean).join(" · ")}</p>
			</div>
		{/if}
	</li>
{/snippet}

<Panel>
	{#if app.settings && !app.settings.memorySummaries}
		<EmptyState title={t("memory.off")}><Button onclick={() => app.change({ memorySummaries: true })}>{t("memory.turnOn")}</Button></EmptyState>
	{:else}
		<section aria-label={t("memory.remember")}>
			<div class="top">
				<p class="note" role="status">{working ? t("memory.working") : waiting?.count ? t("memory.waiting", { count: `${waiting.count}${waiting.more ? "+" : ""}` }) : loaded ? t("memory.done") : ""}</p>
				{#if !rooms && facts.length + summaries.length}<IconButton icon="relation" label={t("space.open")} onclick={() => (mapped = true)} />{/if}
				<OptionsPanel icon="filter" label={t("memory.options")} {settings} onreset={viewer || hidden ? () => ((viewer = ""), (hidden = false)) : undefined} />
			</div>
			{#if work?.status === "failed"}<p class="problem" role="alert">{explain(work.error)}</p>{/if}
			<div class="top"><Button disabled={!choice || !channels.length || working || starting} onclick={remember}><Icon name="memory" small />{t("memory.start")}</Button><Hint label={t("memory.aboutCost")} text={t("memory.cost")} /></div>
		</section>
		{#if !rooms}<ChapterSummaries {story} />{/if}
		{#if summaries.length}
			<details open>
				<summary>{t("memory.summaries")} <small>{summaries.length}</small></summary>
				<ul aria-label={t("memory.summaries")}>{#each summaries as memory (`${memory.kind}:${memory.id}`)}{@render card(memory)}{/each}</ul>
				{#if !rooms && loose.length >= FEWEST}<Button disabled={!choice || joining} onclick={join}><Icon name="list" small />{t(joining ? "memory.joining" : "memory.join", { count: String(loose.length) })}</Button>{/if}
			</details>
		{/if}
		<details open>
			<summary>{t("side.memory")} <small>{facts.length}</small></summary>
			{#if facts.length}
				<ul aria-label={t("side.memory")}>{#each facts.slice(0, most) as memory (`${memory.kind}:${memory.id}`)}{@render card(memory)}{/each}</ul>
				{#if facts.length > most}<Button onclick={() => (most += PAGE)}>{t("library.moreImages")}</Button>{/if}
			{:else if loaded}
				<p class="note">{t("memory.nothing")}</p>
			{/if}
		</details>
	{/if}
</Panel>

{#if mapped}
	{#await import("./MemoryMapDialog.svelte") then { default: MemoryMapDialog }}<MemoryMapDialog memories={inOrder} used={recalled} {people} onshow={memory => ((mapped = false), app.show(story.id, memory.seq))} onclose={() => (mapped = false)} />{/await}
{/if}
{#if editing}
	<Dialog title={t("memory.edit")} onclose={() => (editing = null)}>
		<form onsubmit={submit}>
			<TextField label={t("memory.text")} rows={5} bind:value={draft} />
			<p class="note">{t("memory.editHelp")}</p>
			<Button look="primary" type="submit" disabled={!draft.trim()}>{t("common.save")}</Button>
		</form>
	</Dialog>
{/if}

<style>
	form {
		display: flex;
		flex-direction: column;
		gap: var(--space-16);
	}
	.top {
		display: flex;
		align-items: center;
		gap: var(--space-4);
	}
	.top p {
		flex: 1;
	}
	summary {
		margin-bottom: var(--space-8);
		color: var(--color-text-soft);
		font: var(--text-caption-strong);
		cursor: pointer;
	}
	summary small {
		font-weight: var(--weight-regular);
	}
	ul {
		display: flex;
		flex-direction: column;
		gap: var(--space-2);
		margin: 0 0 var(--space-8);
		padding: 0;
		list-style: none;
	}
	li {
		display: grid;
		grid-template-columns: minmax(0, 1fr) auto;
		align-items: start;
		border-radius: var(--radius-control);
		background-color: var(--color-card);
		--color-input: var(--color-input-card);
		font: var(--text-body);
	}
	li > button {
		display: flex;
		gap: var(--space-6);
		min-width: 0;
		padding: var(--space-8) var(--space-12);
		border: 0;
		border-radius: var(--radius-control);
		background: transparent;
		text-align: left;
	}
	li > button > :global(.icon) {
		flex-shrink: 0;
		margin-top: 0.1875rem;
		color: var(--color-accent-text);
	}
	.text {
		display: -webkit-box;
		overflow: hidden;
		-webkit-box-orient: vertical;
		-webkit-line-clamp: 2;
		line-clamp: 2;
		overflow-wrap: anywhere;
	}
	.text small {
		color: var(--color-text-soft);
		font: var(--text-caption);
	}
	.full {
		display: block;
		white-space: pre-line;
	}
	.faded .text {
		opacity: var(--opacity-off);
	}
	.more {
		display: flex;
		grid-column: 1 / -1;
		flex-direction: column;
		gap: var(--space-4);
		padding: 0 var(--space-12) var(--space-8);
		color: var(--color-text-soft);
		font: var(--text-caption);
	}
	form .note {
		color: var(--color-text-soft);
		font: var(--text-caption);
	}
	.problem {
		color: var(--color-danger-text);
		font: var(--text-caption);
	}
</style>
