<script lang="ts">
	import { untrack } from "svelte";
	import type { MemoryMutationActionV1 as Change, StoryRecordV1_Serialize as Story, UsedMemoryRefV1 as Used } from "$/lib/bindings";
	import { explain } from "$/i18n/errors";
	import { t } from "$/i18n/index.svelte";
	import Button from "$/ui/Button.svelte";
	import Dialog from "$/ui/Dialog.svelte";
	import Icon from "$/ui/Icon.svelte";
	import Menu from "$/ui/Menu.svelte";
	import { showError } from "$/ui/notices.svelte";
	import Picker from "$/ui/Picker.svelte";
	import Switch from "$/ui/Switch.svelte";
	import TextField from "$/ui/TextField.svelte";
	import { useApp } from "../state.svelte";
	import ChapterSummaries from "./ChapterSummaries.svelte";
	import Filters from "./Filters.svelte";
	import { isEntry } from "./moments";
	import { memoriesOf, type Memory } from "./memories";
	import Panel from "./Panel.svelte";
	import People from "./People.svelte";

	let { story }: { story: Story } = $props();
	const app = useApp();
	const { commands, tasks } = app;
	const views = ["summaries", "pinned", "knowledge", "feelings", "recent", "recalled"] as const;
	let view = $state<(typeof views)[number]>("summaries");
	let viewer = $state("");
	let hidden = $state(false);
	let all = $state.raw<Memory[]>([]);
	let used = $state.raw<Used[]>([]);
	/** How many entries came after the last one that was gathered. */
	let waiting = $state<{ count: number; more: boolean } | null>(null);
	/** Gathering is one of the calls the person allows in the budget settings. */
	let allowed = $state<boolean | null>(null);
	let loaded = $state(false);
	let editing = $state.raw<Memory | null>(null);
	let draft = $state("");
	let asked = 0;

	const people = $derived([story.personaId, ...app.castOf(story.id)].flatMap(id => app.person(id) ?? []));
	const SCENE = "scene";
	const request = $derived(app.generationRequest(story.id));
	const work = $derived(
		tasks.snapshot?.tasks.filter(task => task.taskType === "memory_extract_v1" && task.scopeKey === `story:${story.id}:${SCENE}`).reduce<NonNullable<typeof tasks.snapshot>["tasks"][number] | undefined>((a, b) => (!a || BigInt(b.createdAtMs) > BigInt(a.createdAtMs) ? b : a), undefined),
	);
	const working = $derived(work?.status === "pending" || work?.status === "running");
	const joining = $derived(tasks.snapshot?.tasks.some(task => task.taskType === "memory_compress_v1" && task.scopeKey === `story:${story.id}:${SCENE}` && (task.status === "pending" || task.status === "running")) ?? false);
	const stamp = $derived(JSON.stringify([app.changes, story.updatedAtMs, work?.id, work?.status, joining, viewer, hidden, people.map(p => p.id)]));
	$effect(() => {
		void stamp;
		untrack(() => void load());
	});
	async function load() {
		const mine = ++asked;
		const list = (viewerIds: string[] | null) => commands.memoryListV1({ storyId: story.id, viewerIds, groupSecretFilter: false, includeInactive: hidden });
		try {
			const [snapshot, known, watermark, budget, recall] = await Promise.all([
				list(viewer ? [viewer] : null),
				Promise.all(people.map(async ({ id }) => ({ person: id, snapshot: await list([id]), summaries: await commands.memoryListSummariesV1(story.id, [id], hidden) }))),
				commands.memoryGetWatermarkV1(story.id, SCENE),
				commands.providerGetBudgetV1(),
				request && !request.narrator ? commands.memoryRecallPreviewV1({ storyId: story.id, channel: SCENE, speakerIds: request.speakerIds, audienceIds: request.audienceIds, groupSecretFilter: request.groupSecretFilter, profileId: request.profileId }) : null,
			]);
			const rest = await commands.storyTimelinePageV1({ storyId: story.id, channel: SCENE, afterSeq: watermark.lastExtractedSeq, limit: 100 });
			if (mine !== asked) return;
			all = memoriesOf(snapshot, known).filter(m => !viewer || m.who.includes(viewer));
			allowed = budget.policy.autoPaidEnabled;
			waiting = { count: rest.events.filter(isEntry).length, more: rest.hasMore };
			used = recall?.usedMemories ?? [];
			loaded = true;
		} catch (error) {
			if (mine === asked) showError(t("error.load"), error);
		}
	}
	const shown = $derived.by(() => {
		if (view === "pinned") return all.filter(m => m.pinned);
		if (view === "recalled") return used.flatMap(u => all.find(m => m.id === u.memoryId) ?? []);
		return all.filter(m => m.group === view);
	});
	/** What is known about one thing, next to each other: people may know it differently, or not at all. */
	const topics = $derived.by(() => {
		const found = new Map<string, Memory[]>();
		for (const m of shown) found.set(m.topic, [...(found.get(m.topic) ?? []), m]);
		return [...found.values()];
	});
	const unaware = (group: Memory[]) => (viewer ? [] : people.filter(p => !group.some(m => m.who.includes(p.id))));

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
		if (!request || joining) return;
		try {
			const { episodes } = await commands.memoryListSummariesV1(story.id, [app.readerOf(story.id) ?? ""], false);
			const seqs = episodes.flatMap(e => [BigInt(e.startSeq), BigInt(e.endSeq)]);
			if (!seqs.length) return;
			const [startSeq, endSeq] = [seqs.reduce((a, b) => (a < b ? a : b)), seqs.reduce((a, b) => (a > b ? a : b))].map(String);
			await commands.memoryCompressStartV1({ requestId: crypto.randomUUID(), storyId: story.id, channel: SCENE, tier: 2, startSeq, endSeq, profileId: request.profileId, modelOverride: request.modelOverride });
			await tasks.resync();
		} catch (error) {
			showError(t("error.send"), error);
		}
	}
	async function remember() {
		if (!request || starting || working) return;
		starting = true;
		try {
			await commands.memoryExtractStartV1({ requestId: crypto.randomUUID(), storyId: story.id, channel: SCENE, profileId: request.profileId, modelOverride: request.modelOverride, includeEpisode: true });
			await tasks.resync();
		} catch (error) {
			showError(t("error.send"), error);
		} finally {
			starting = false;
		}
	}
</script>

{#snippet card(memory: Memory)}
	<article class:pinned={memory.pinned} class:faded={memory.hidden || memory.over}>
		<div class="text">
			{#if memory.title}<b>{memory.title}</b>{/if}
			<p>{memory.text}</p>
			{#if memory.detail && memory.detail !== memory.text}<p class="note">{memory.detail}</p>{/if}
		</div>
		<Menu
			label={t("memory.menu", { text: memory.title || memory.text })}
			items={[
				...(BigInt(memory.seq) > 0n ? [{ label: t("moment.open"), icon: "stories" as const, run: () => app.show(story.id, memory.seq) }] : []),
				{ label: t(memory.pinned ? "memory.unpin" : "memory.pin"), icon: "pin", run: () => change(memory, { action: memory.pinned ? "unpin" : "pin" }) },
				{ label: t("memory.edit"), icon: "edit", run: () => ((draft = memory.editable), (editing = memory)) },
				{ label: t(memory.hidden ? "memory.restore" : "memory.forget"), icon: memory.hidden ? "undo" : "trash", danger: !memory.hidden, separated: true, run: () => change(memory, { action: memory.hidden ? "unsuppress" : "suppress" }) },
			]}
		/>
		<footer>
			<People ids={memory.who} />
			<span>{[memory.date, memory.pinned && t("memory.important"), memory.hidden ? t("memory.forgotten") : memory.over && t("memory.over")].filter(Boolean).join(" · ")}</span>
		</footer>
	</article>
{/snippet}

<Panel>
	<Filters label={t("memory.views")} value={view} options={views.map(v => ({ value: v, label: t(`memory.${v}`) }))} onchange={value => (view = value)} />
	{#if view === "summaries"}
		<ChapterSummaries {story} />
		<h2>{t("memory.gathered")}</h2>
	{/if}
	{#if view !== "recalled"}
		<div class="row">
			<span aria-hidden="true">{t("memory.viewer")}</span>
			<div class="control"><Picker label={t("memory.viewer")} value={viewer} options={[{ value: "", label: t("memory.everyone") }, ...people.map(p => ({ value: p.id, label: p.name, person: p }))]} onchange={value => (viewer = value)} /></div>
		</div>
	{:else}
		<p class="note">{t(request?.narrator ? "memory.recalledNarrator" : "memory.recalledHelp")}</p>
	{/if}
	<div class="list">
		{#if view === "knowledge"}
			{#each topics as group (group[0].id)}
				<div class="topic">
					{#each group as memory (memory.id)}{@render card(memory)}{/each}
					{#if unaware(group).length}<p class="note">{t("memory.unaware", { names: unaware(group).map(p => p.name).join(", ") })}</p>{/if}
				</div>
			{/each}
		{:else}
			{#each shown as memory (`${memory.kind}:${memory.id}`)}{@render card(memory)}{/each}
		{/if}
		{#if loaded && !shown.length}<p class="none">{t("memory.nothing")}</p>{/if}
	</div>
	<div class="toggle"><span aria-hidden="true">{t("memory.showForgotten")}</span><Switch label={t("memory.showForgotten")} checked={hidden} onchange={on => (hidden = on)} /></div>
	<hr />
	<section>
		<h2>{t("memory.remember")}</h2>
		<p class="note" role="status">{working ? t("memory.working") : waiting?.count ? t("memory.waiting", { count: `${waiting.count}${waiting.more ? "+" : ""}` }) : loaded ? t("memory.done") : ""}</p>
		{#if work?.status === "failed"}<p class="problem" role="alert">{explain(work.error)}</p>{/if}
		{#if allowed}
			<Button disabled={!request || working || starting} onclick={remember}><Icon name="memory" small />{t("memory.start")}</Button>
			<p class="note">{t("memory.cost")}</p>
			{#if loose.length >= FEWEST}<Button disabled={!request || joining} onclick={join}><Icon name="list" small />{t(joining ? "memory.joining" : "memory.join", { count: String(loose.length) })}</Button>{/if}
		{:else if allowed === false}
			<p class="note">{t("memory.notAllowed")}</p>
			<Button onclick={() => app.router.go({ page: "settings", tab: "budget" })}>{t("memory.allow")}</Button>
		{/if}
	</section>
</Panel>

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
	.list,
	.topic,
	form {
		display: flex;
		flex-direction: column;
		gap: var(--space-2);
	}
	form {
		gap: var(--space-4);
	}
	.topic {
		gap: 0.125rem;
		padding-bottom: var(--space-2);
	}
	article {
		display: grid;
		grid-template-columns: minmax(0, 1fr) auto;
		gap: 0 var(--space-1);
		padding: var(--space-2) var(--space-2) var(--space-2) var(--space-3);
		border-radius: var(--radius-sm);
		background: var(--bg-main);
		font-size: var(--fs-secondary);
	}
	.pinned {
		box-shadow: inset 0.1875rem 0 0 var(--accent);
	}
	.faded .text {
		opacity: 0.55;
	}
	.text {
		padding-top: 0.25rem;
		overflow-wrap: anywhere;
		user-select: text;
	}
	footer {
		display: flex;
		grid-column: 1 / -1;
		align-items: center;
		justify-content: space-between;
		gap: var(--space-2);
		min-width: 0;
		margin-top: var(--space-2);
		color: var(--text-secondary);
		font-size: var(--fs-caption);
	}
	footer > span {
		flex-shrink: 0;
	}
	.none {
		padding: var(--space-5) 0;
		color: var(--text-secondary);
		font-size: var(--fs-secondary);
		text-align: center;
	}
	.toggle {
		display: flex;
		align-items: center;
		justify-content: space-between;
		gap: var(--space-2);
		font-size: var(--fs-secondary);
	}
	form .note {
		color: var(--text-secondary);
		font-size: var(--fs-caption);
	}
	.problem {
		color: var(--danger);
		font-size: var(--fs-caption);
	}
</style>
