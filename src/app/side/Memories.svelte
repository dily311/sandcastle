<script lang="ts">
	import { drop } from "$/app/drop";
	import { untrack } from "svelte";
	import { SvelteSet } from "svelte/reactivity";
	import type { MemoryMutationActionV1 as Change, StoryRecordV1_Serialize as Story, UsedMemoryRefV1 as Used } from "$/lib/bindings";
	import { explain } from "$/i18n/errors";
	import { t } from "$/i18n/index.svelte";
	import Button from "$/ui/Button.svelte";
	import Dialog from "$/ui/Dialog.svelte";
	import EmptyState from "$/ui/EmptyState.svelte";
	import Icon from "$/ui/Icon.svelte";
	import type { IconName } from "$/ui/icons";
	import Menu from "$/ui/Menu.svelte";
	import { showError, showInfo } from "$/ui/notices.svelte";
	import SearchField from "$/ui/SearchField.svelte";
	import OptionsPanel, { type Setting } from "$/ui/OptionsPanel.svelte";
	import { pick, saveFile } from "../files";
	import { MEMORY } from "../router.svelte";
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
	const FEW = 6;
	let every = $state(false);
	let query = $state("");
	let oldest = $state(false);
	let kind = $state<"" | "knowledge" | "feelings">("");
	/** Things marked to be changed together, while they are being picked. */
	let picked = $state.raw<SvelteSet<string> | null>(null);
	/** How many entries came after the last one that was gathered. */
	let waiting = $state<{ count: number; more: boolean } | null>(null);
	let loaded = $state(false);
	/** The memory whose words are changed, or a new one. */
	let editing = $state.raw<Memory | "new" | null>(null);
	let draft = $state("");
	let asked = 0;

	const people = $derived([story.personaId, ...app.castOf(story.id)].flatMap(id => app.person(id) ?? []));
	const SCENE = "scene";
	const channels = $derived(rooms ?? [SCENE]);
	/** The first channel that has something new. */
	let next = $state<string | null>(null);
	const choice = $derived(app.memoryChoice);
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
	const recalled = $derived(new Set(used.map(u => u.memoryId)));
	const keyOf = (m: Memory) => `${m.kind}:${m.id}`;
	const words = $derived(query.trim().toLocaleLowerCase());
	/** What the next reply brings back comes first, then what matters most, then the newest. */
	const rank = (m: Memory) => (recalled.has(m.id) ? 2 : 0) + Number(m.pinned);
	const inOrder = $derived(oldest ? all.toReversed() : all.toSorted((a, b) => rank(b) - rank(a)));
	const found = $derived(inOrder.filter(m => (!words || `${m.title} ${m.text} ${m.detail} ${ownerOf(m) ?? ""}`.toLocaleLowerCase().includes(words)) && (!kind || m.group === kind)));
	const summaries = $derived(found.filter(m => m.group === "summaries"));
	const recent = $derived(found.filter(m => m.group === "recent"));
	const facts = $derived(found.filter(m => m.group === "knowledge" || m.group === "feelings"));
	const few = $derived(every || words || picked ? facts : facts.filter((m, i) => i < FEW || keyOf(m) === open));
	/** People may know a thing differently, or not at all. */
	const unaware = (m: Memory) => (viewer || m.group !== "knowledge" ? [] : people.filter(p => !all.some(one => one.topic === m.topic && one.who.includes(p.id))));
	/** Beliefs and feelings are one person's. */
	const ownerOf = (m: Memory) => (m.kind === "character_belief" || m.kind === "character_memory" ? app.person(m.who[0])?.name : undefined);
	let mapped = $state<"space" | "people" | null>(null);
	/** Asked before a paid call. */
	let summing = $state(false);
	const settings = $derived<Setting[]>([
		{ id: "kind", label: t("memory.kind"), choices: (["", "knowledge", "feelings"] as const).map(value => ({ label: value ? t(`memory.${value}`) : t("memory.allKinds"), checked: kind === value, pick: () => (kind = value) })) },
		{ id: "order", label: t("memory.order"), choices: [false, true].map(first => ({ label: t(first ? "memory.oldest" : "memory.newest"), checked: oldest === first, pick: () => (oldest = first) })) },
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
	/** Everyone here knows what is written by hand. */
	const add = (title: string, detail = "", storyDate: string | null = null) => commands.memoryUpsertWorldFactV1({ storyId: story.id, kind: "event", factKey: `own:${crypto.randomUUID()}`, title, detail, originSeq: "0", storyDate, witnessIds: people.map(p => p.id) });
	function edit(memory: Memory | "new") {
		draft = memory === "new" ? "" : memory.editable;
		[editing, open] = [memory, memory === "new" ? null : keyOf(memory)];
	}
	async function submit() {
		const [memory, text] = [editing, draft.trim()];
		editing = null;
		if (!memory || !text) return;
		if (memory !== "new") return text === memory.editable ? undefined : change(memory, { action: "edit", text });
		try {
			open = `world_fact:${(await add(text)).id}`;
		} catch (error) {
			showError(t("error.save"), error);
		}
		await load();
	}
	async function changeAll(action: "pin" | "unpin" | "suppress") {
		const chosen = facts.filter(m => picked?.has(keyOf(m)));
		picked = action === "suppress" ? null : picked;
		try {
			for (const { kind, id } of chosen) await commands.memoryMutateItemV1({ storyId: story.id, kind, itemId: id, action: { action } });
		} catch (error) {
			showError(t("error.save"), error);
		}
		// A changed memory is a new one to the engine.
		if (picked) picked = new SvelteSet();
		await load();
	}
	const send = () => saveFile(`${story.title.replace(/[\\/:*?"<>|]/g, "_")} - ${t("side.memory")}.json`, new Blob([JSON.stringify(all.filter(m => m.group !== "summaries").map(m => ({ text: m.text, detail: m.detail, date: m.date, about: ownerOf(m) })), null, 2)], { type: "application/json" })).catch(error => showError(t("error.export"), error));
	/** Takes back what was sent out. Beliefs and feelings come as things that are known, with whose they were. */
	async function bring(given?: File[]) {
		const [file] = given ?? (await pick(".json", false));
		if (!file) return;
		let count = 0;
		try {
			const read: unknown = JSON.parse(await file.text());
			for (const one of Array.isArray(read) ? read : []) {
				if (typeof one?.text !== "string" || !one.text.trim()) continue;
				await add(typeof one.about === "string" && one.about ? `${one.about}: ${one.text}` : one.text, typeof one.detail === "string" ? one.detail : "", typeof one.date === "string" && one.date ? one.date : null);
				count++;
			}
			showInfo(t("memory.brought", { count: String(count) }));
		} catch (error) {
			showError(t("error.import", { file: file.name }), error);
		}
		await load();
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
			await commands.memoryCompressStartV1({ requestId: crypto.randomUUID(), storyId: story.id, channel: SCENE, tier: 2, startSeq, endSeq, profileId: choice.profile.id, modelOverride: choice.model, ...app.sealed() });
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
			await commands.memoryExtractStartV1({ requestId: crypto.randomUUID(), storyId: story.id, channel, profileId: choice.profile.id, modelOverride: choice.model, includeEpisode: true, ...app.sealed() });
			await tasks.resync();
		} catch (error) {
			showError(t("error.send"), error);
		} finally {
			starting = false;
		}
	}
</script>

{#snippet writing(label: string)}
	<form class="card" onsubmit={e => (e.preventDefault(), void submit())}>
		<!-- svelte-ignore a11y_autofocus -->
		<textarea autofocus rows="3" aria-label={label} bind:value={draft} onkeydown={e => e.key === "Escape" && (e.stopPropagation(), (editing = null))}></textarea>
		<div class="actions"><Button onclick={() => (editing = null)}>{t("common.cancel")}</Button><Button look="primary" type="submit" disabled={!draft.trim()}>{t("common.save")}</Button></div>
	</form>
{/snippet}
{#snippet card(memory: Memory)}
	{@const key = keyOf(memory)}
	{@const marks = memory.group === "summaries" || memory.group === "recent" ? null : picked}
	{@const full = !marks && open === key}
	{@const name = ownerOf(memory)}
	<li>
		{#if editing === memory}{@render writing(t("memory.edit"))}
		{:else}
			<div class="card" class:faded={memory.hidden || memory.over}>
				<button type="button" class="head sc-press" role={marks ? "checkbox" : undefined} aria-checked={marks ? marks.has(key) : undefined} aria-expanded={marks ? undefined : full} onclick={() => (marks ? void (marks.has(key) ? marks.delete(key) : marks.add(key)) : (open = full ? null : key))}>
					{#if marks}<i class="box">{#if marks.has(key)}<Icon name="check" small />{/if}</i>{/if}
					<span><span class="text" class:full>{#if memory.title}<b>{memory.title}</b>{" · "}{:else if name}<small>{name}</small>{" "}{/if}{memory.text}</span>
					<small>{[t(`memory.${memory.group}`), memory.date, recalled.has(memory.id) && t("memory.next"), memory.pinned && t("memory.pinned"), memory.hidden ? t("memory.forgotten") : memory.over && t("memory.over")].filter(Boolean).join(" · ")}</small></span>
				</button>
				{#if full}
					<div class="more">
						{#if memory.detail && memory.detail !== memory.text}<p>{memory.detail}</p>{/if}
						<People ids={memory.who} />
						{#if unaware(memory).length}<p>{t("memory.unaware", { names: unaware(memory).map(p => p.name).join(", ") })}</p>{/if}
						<div class="actions">
							<Button onclick={() => edit(memory)}>{t("memory.change")}</Button>
							<Button onclick={() => change(memory, { action: memory.pinned ? "unpin" : "pin" })}>{t(memory.pinned ? "memory.unpin" : "memory.pin")}</Button>
							{#if !rooms && BigInt(memory.seq) > 0n}<Button onclick={() => app.show(story.id, memory.seq)}>{t("moment.open")}</Button>{/if}
							<Button look={memory.hidden ? "plain" : "danger"} onclick={() => change(memory, { action: memory.hidden ? "unsuppress" : "suppress" })}>{t(memory.hidden ? "memory.restore" : "memory.forget")}</Button>
						</div>
					</div>
				{/if}
			</div>
		{/if}
	</li>
{/snippet}
{#snippet tool(icon: IconName, label: string, run: () => void, whole = label)}<button type="button" class="tool wide sc-edge sc-press" aria-label={whole} title={whole} onclick={run}><Icon name={icon} />{label}</button>{/snippet}

<Panel>
	{#if app.settings && !app.settings.memoryModel}
		{#if !rooms && !app.transport.remote}
			{@render tool("search", t("assistant.open"), () => app.openAssistant(story.id), t("assistant.title"))}
		{/if}
		<EmptyState title={t("memory.off")}><Button onclick={() => app.router.go({ page: "settings", tab: "chat", item: MEMORY })}>{t("memory.turnOn")}</Button></EmptyState>
	{:else}
		{#if picked}
			{@const marks = picked}
			<div class="top">
				<b>{t("memory.picked", { count: String(marks.size) })}</b>
				<Button onclick={() => (marks.size === facts.length ? marks.clear() : facts.forEach(m => marks.add(keyOf(m))))}>{t(marks.size === facts.length ? "shape.none" : "shape.all")}</Button>
				<Button onclick={() => (picked = null)}>{t("memory.finish")}</Button>
			</div>
		{:else}
			<div class="tools" class:three={rooms} {@attach drop(".json", bring, { over: "[role=tabpanel]", one: true })}>
				{@render tool("list", t("memory.summarize"), () => (summing = true))}
				{#if !rooms}
					{@render tool("relation", t("memory.relations"), () => (mapped = "people"))}
					{@render tool("model", "3D", () => (mapped = "space"))}
					{@render tool("ask", t("memory.ask"), () => app.openAgent(story.id))}
					{#if !app.transport.remote}
						{@render tool("search", t("assistant.open"), () => app.openAssistant(story.id), t("assistant.title"))}
					{/if}
				{/if}
				{@render tool("edit", t("memory.change"), () => ([picked, open, editing] = [new SvelteSet(), null, null]), t("memory.changeMany"))}
				<div class="tool sc-edge">
					<Menu label={t("memory.others")} icon="more" items={[{ label: t("memory.add"), icon: "plus", run: () => ((query = ""), edit("new")) }, { label: t("side.fromFile"), icon: "folder", run: () => void bring() }, { label: t("menu.export"), icon: "download", disabled: !all.length, run: () => void send() }]}>
						{#snippet face()}<span>{t("memory.others")}</span>{/snippet}
					</Menu>
				</div>
			</div>
			{#if working || work?.status === "failed" || waiting?.count}
				<p class={work?.status === "failed" ? "problem" : "note"} role={work?.status === "failed" ? "alert" : "status"}>{working ? t("memory.working") : work?.status === "failed" ? explain(work.error) : t("memory.waiting", { count: `${waiting!.count}${waiting!.more ? "+" : ""}` })}</p>
			{/if}
		{/if}
		<div class="top">
			<SearchField label={t("memory.search")} bind:value={query} />
			<OptionsPanel icon="filter" label={t("memory.options")} {settings} onreset={viewer || hidden || kind || oldest ? () => ((viewer = ""), (hidden = false), (kind = ""), (oldest = false)) : undefined} />
		</div>
		{#if !picked && !kind && (summaries.length || (!rooms && !words))}
			<section aria-label={t("memory.plot")}>
				<h2>{t("memory.plot")}</h2>
				{#if !rooms && !words}<ChapterSummaries {story} />{/if}
				{#if summaries.length}<ul aria-label={t("memory.summaries")}>{#each summaries as memory (keyOf(memory))}{@render card(memory)}{/each}</ul>{/if}
			</section>
		{/if}
		<section aria-label={t("memory.long")}>
			<h2>{t("memory.long")}<small>{facts.length}</small></h2>
			{#if editing === "new"}{@render writing(t("memory.add"))}{/if}
			{#if facts.length}
				<ul aria-label={t("side.memory")}>{#each few as memory (keyOf(memory))}{@render card(memory)}{/each}</ul>
				{#if facts.length > FEW && !words && !picked}<button type="button" class="rest sc-press" onclick={() => (every = !every)}>{every ? t("memory.fewer") : t("memory.rest", { count: String(facts.length - FEW) })}</button>{/if}
			{:else if loaded && editing !== "new"}
				<p class="note">{t(all.length ? "common.noMatch" : "memory.nothing")}</p>
			{/if}
		</section>
		{#if picked}
			<div class="bulk">
				<Button disabled={!picked.size} onclick={() => changeAll("pin")}>{t("memory.pin")}</Button>
				<Button disabled={!picked.size} onclick={() => changeAll("unpin")}>{t("memory.unpin")}</Button>
				<Button look="danger" disabled={!picked.size} onclick={() => changeAll("suppress")}>{t("memory.forget")}</Button>
			</div>
		{:else if recent.length}
			<section aria-label={t("memory.short")}>
				<h2>{t("memory.short")}<small>{recent.length}</small></h2>
				<ul aria-label={t("memory.short")}>{#each recent as memory (keyOf(memory))}{@render card(memory)}{/each}</ul>
			</section>
		{/if}
	{/if}
</Panel>

{#if mapped}
	{@const view = mapped}
	{#await import("./MemoryMapDialog.svelte") then { default: MemoryMapDialog }}<MemoryMapDialog {view} memories={all.toSorted((a, b) => Number(b.pinned) - Number(a.pinned))} used={recalled} {people} onshow={memory => ((mapped = null), app.show(story.id, memory.seq))} onclose={() => (mapped = null)} />{/await}
{/if}
{#if summing}
	<Dialog title={t("memory.start")} onclose={() => (summing = false)}>
		<p>{waiting?.count ? t("memory.waiting", { count: `${waiting.count}${waiting.more ? "+" : ""}` }) : t("memory.done")}</p>
		<p>{t("memory.cost")}</p>
		<div class="actions end">
			{#if !rooms && loose.length >= FEWEST}<Button disabled={!choice || joining} onclick={() => ((summing = false), void join())}>{t(joining ? "memory.joining" : "memory.join", { count: String(loose.length) })}</Button>{/if}
			<Button look="primary" disabled={!choice || !channels.length || working || starting} onclick={() => ((summing = false), void remember())}>{t("memory.start")}</Button>
		</div>
	</Dialog>
{/if}

<style>
	.tools {
		display: grid;
		grid-template-columns: repeat(6, minmax(0, 1fr));
		gap: var(--space-4);
	}
	.three {
		grid-template-columns: repeat(3, minmax(0, 1fr));
	}
	.tool {
		--press-rest: var(--color-card);
		--edge: var(--color-card-line);
		display: grid;
		place-content: center;
		justify-items: center;
		gap: var(--space-4);
		min-height: var(--height-item);
		border-radius: var(--radius-control);
		background-color: var(--color-card);
		font: var(--text-caption);
		white-space: nowrap;
	}
	/* The button of the menu fills its place and looks like the others. */
	.tools > div.tool {
		display: flex;
	}
	.tools > div.tool > :global(button) {
		display: flex;
		flex-direction: column-reverse;
		align-items: center;
		justify-content: center;
		gap: var(--space-4);
		height: 100%;
		padding: 0;
		background-color: transparent;
		font: inherit;
	}
	.tools > div.tool > :global(button > .icon) {
		--box: var(--size-icon);
		--glyph: var(--size-icon-glyph);
		color: inherit;
	}
	.top {
		display: flex;
		align-items: center;
		gap: var(--space-4);
	}
	/* The field is the label around it. */
	.top > :global(label > input[type="search"]) {
		min-height: 0;
		padding: 0;
		background: transparent;
	}
	.top > b,
	.top > :global(label) {
		flex: 1;
		min-width: 0;
	}
	h2 {
		justify-content: flex-start;
	}
	ul {
		display: flex;
		flex-direction: column;
		gap: var(--space-6);
		margin: 0;
		padding: 0;
		list-style: none;
	}
	.card {
		border-radius: var(--radius-control);
		background-color: var(--color-card);
		--color-input: var(--color-input-card);
		font: var(--text-body);
	}
	form.card {
		display: flex;
		flex-direction: column;
		gap: var(--space-8);
		padding: var(--space-8) var(--space-12);
	}
	.head {
		display: flex;
		align-items: flex-start;
		gap: var(--space-10);
		width: 100%;
		padding: var(--space-8) var(--space-12);
		border-radius: inherit;
		text-align: left;
	}
	/* Being read in full, or marked, is told by more than a color. */
	.head:is([aria-expanded="true"], [aria-checked="true"]) {
		background-color: transparent;
		color: inherit;
	}
	.head > span {
		flex: 1;
		min-width: 0;
	}
	.box {
		display: grid;
		flex: none;
		place-items: center;
		width: var(--space-20);
		height: var(--space-20);
		border: var(--stroke-thin) solid var(--color-line-strong);
		border-radius: var(--radius-small);
	}
	.text {
		display: -webkit-box;
		overflow: hidden;
		-webkit-box-orient: vertical;
		-webkit-line-clamp: 2;
		line-clamp: 2;
		overflow-wrap: anywhere;
	}
	.full {
		display: block;
		white-space: pre-line;
	}
	.faded .text {
		opacity: var(--opacity-off);
	}
	small {
		color: var(--color-text-soft);
		font: var(--text-caption);
	}
	.more {
		display: flex;
		flex-direction: column;
		gap: var(--space-6);
		padding: 0 var(--space-12) var(--space-10);
		color: var(--color-text-soft);
		font: var(--text-caption);
	}
	.actions {
		display: flex;
		flex-wrap: wrap;
		gap: var(--space-6);
	}
	form .actions,
	.end {
		justify-content: flex-end;
	}
	.rest {
		min-height: var(--height-row);
		border-radius: var(--radius-control);
		color: var(--color-text-soft);
		font: var(--text-caption);
	}
	.bulk {
		position: sticky;
		z-index: var(--layer-bar);
		bottom: 0;
		display: flex;
		flex-wrap: wrap;
		gap: var(--space-6);
		padding: var(--space-8) 0;
		background-color: var(--color-panel);
	}
	.problem {
		color: var(--color-danger-text);
		font: var(--text-caption);
	}
</style>
