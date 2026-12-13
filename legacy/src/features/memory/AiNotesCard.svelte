<script lang="ts">
	// AI 메모 (M49): 답변을 쓰는 AI가 남긴 전환점·목표·규칙과 직접 쓴 메모를 카드로. 메시지 meta.memoryNotes와 대화 meta.manualNotes를 모아 보여준다.
	// 고치기·지우기·고정·순서는 메모 id로. 고정은 찾기 쉽게 위로 모으는 표시일 뿐(종류+키에 걸려 같은 키를 다시 써도 이어짐). AI 호출 없음.
	import { _ } from "svelte-i18n";
	import { onMount } from "svelte";
	import { ArrowDown, ArrowUp, Check, ChevronRight, CornerDownRight, Languages, Pencil, Pin, PinOff, Plus, Trash2, X } from "@lucide/svelte";
	import type { AiNoteRow_Serialize, AiNotesView_Serialize, NoteKind } from "$ipc/bindings";
	import { Badge, Button, Dialog, Field, HelpTip, IconButton, Input, Select, Textarea } from "$shared/ui";
	import { call, commands } from "$shared/ipc/client";
	import type { Conversation } from "$features/character/library.svelte";
	import { memoryTranslate } from "./memoryTranslate.svelte";
	import { plugins } from "$shared/stores/plugins.svelte";

	let {
		conv,
		reloadKey = "",
		onopen,
		hideAdd = false,
	}: {
		conv: Conversation;
		reloadKey?: string | number;
		onopen?: (conversationId: string, messageId: string) => void;
		/** 메모 추가 버튼을 메모리 탭 맨 위 버튼 묶음에 둘 때 (M94) */
		hideAdd?: boolean;
	} = $props();

	const src = { source: "memory" };
	let open = $state(true);
	let view = $state<AiNotesView_Serialize | null>(null);
	let busy = $state(false);
	let editing = $state<string | null>(null);
	let editText = $state("");
	let adding = $state(false);
	let addKind = $state<NoteKind>("goal");
	let addKey = $state("");
	let addText = $state("");

	const KINDS: NoteKind[] = ["goal", "rule", "turn"];
	const kindOptions = $derived(KINDS.map((k) => ({ value: k, label: $_(`aiNotes.kind.${k}`) })));
	const rows = $derived(view?.notes ?? []);
	// 번역해서 보기 (M66): 메모리 탭 공용 스위치
	onMount(() =>
		memoryTranslate.register(() => [...rows.map((r) => r.live.note.text), ...(view?.ended ?? []).map((e) => e.note.text), ...(view?.dropped ?? []).map((d) => d.note.text ?? "")]),
	);
	$effect(() => {
		void view;
		memoryTranslate.refresh();
	});
	// 고정한 것은 맨 위에 따로. 나머지는 직접 쓴 것(정한 차례) → AI 메모 종류별 (프롬프트 블록과 같은 차례)
	const pinned = $derived(rows.filter((r) => r.live.pinned));
	const manual = $derived(
		rows.filter((r) => !r.live.pinned && r.live.order !== null).sort((a, b) => (a.live.order ?? 0) - (b.live.order ?? 0)),
	);
	const groups = $derived(
		KINDS.map((k) => ({ kind: k, rows: rows.filter((r) => !r.live.pinned && r.live.order === null && r.live.note.kind === k) })).filter(
			(g) => g.rows.length,
		),
	);
	const textOf = (id: string | null) => rows.find((r) => r.live.note.id === id)?.live.note.text ?? "";

	async function run(p: Promise<AiNotesView_Serialize>) {
		busy = true;
		try {
			view = await call(p, src);
			editing = null;
		} finally {
			busy = false;
		}
	}
	async function load() {
		view = await call(commands.listAiNotes(conv.id), { ...src, silent: true }).catch(() => view);
	}
	$effect(() => {
		void reloadKey;
		void conv.id;
		void load(); // 접혀 있어도 개수를 보여 줌 (DB 읽기 한 번, AI 호출 없음)
	});

	const edit = (r: AiNoteRow_Serialize, text: string | null) => run(commands.editAiNote(conv.id, r.live.note.id, text));
	const pin = (r: AiNoteRow_Serialize) => run(commands.pinAiNote(conv.id, r.live.note.id, !r.live.pinned));
	const move = (r: AiNoteRow_Serialize, up: boolean) => run(commands.moveAiNote(conv.id, r.live.note.id, up));
	export function openAdd() {
		addKind = "goal";
		addKey = "";
		addText = "";
		adding = true;
	}
	async function add() {
		if (!addText.trim()) return;
		await run(commands.addAiNote(conv.id, addKind, addKey, addText));
		adding = false;
	}
</script>

{#snippet card(r: AiNoteRow_Serialize, i: number, list: AiNoteRow_Serialize[], movable: boolean)}
	{@const n = r.live.note}
	<li class="note-card kind-{n.kind}" class:pinned={r.live.pinned} class:out={!r.inBlock}>
		<div class="card-head">
			<div class="badges">
				<Badge tone={n.kind === "goal" ? "accent" : n.kind === "rule" ? "info" : "neutral"}>{$_(`aiNotes.kind.${n.kind}`)}</Badge>
				<Badge>{n.source === "user" ? $_("aiNotes.manual") : $_("aiNotes.ai")}</Badge>
				{#if n.edited}<Badge>{$_("aiNotes.edited")}</Badge>{/if}
				{#if r.similarTo}
					<span title={`${$_("aiNotes.similarTitle")}\n— ${textOf(r.similarTo)}`}><Badge tone="warning">{$_("aiNotes.similar")}</Badge></span>
				{/if}
				{#if !r.inBlock}<span title={$_("aiNotes.outOfBlock")}><Badge>{$_("aiNotes.outBadge")}</Badge></span>{/if}
			</div>
			<IconButton size="sm" label={r.live.pinned ? $_("aiNotes.unpin") : $_("aiNotes.pin")} active={r.live.pinned} disabled={busy} onclick={() => void pin(r)}>
				{#if r.live.pinned}<PinOff />{:else}<Pin />{/if}
			</IconButton>
		</div>
		{#if editing === n.id}
			<Textarea bind:value={editText} autosize rows={2} aria-label={$_("aiNotes.editLabel")} />
		{:else}
			<p class="text">{memoryTranslate.text(n.text)}</p>
		{/if}
		<div class="card-foot">
			<code class="ident">{n.kind}:{n.key}</code>
			<span class="acts">
				{#if editing === n.id}
					<IconButton size="sm" label={$_("aiNotes.save")} disabled={busy || !editText.trim()} onclick={() => void edit(r, editText)}><Check /></IconButton>
					<IconButton size="sm" label={$_("aiNotes.cancel")} onclick={() => (editing = null)}><X /></IconButton>
				{:else}
					{#if movable}
						<IconButton size="sm" label={$_("aiNotes.moveUp")} disabled={busy || i === 0} onclick={() => void move(r, true)}><ArrowUp /></IconButton>
						<IconButton size="sm" label={$_("aiNotes.moveDown")} disabled={busy || i === list.length - 1} onclick={() => void move(r, false)}><ArrowDown /></IconButton>
					{/if}
					{#if r.live.messageId && onopen}
						<IconButton size="sm" label={$_("aiNotes.goToMessage")} onclick={() => onopen(conv.id, r.live.messageId!)}><CornerDownRight /></IconButton>
					{/if}
					<IconButton size="sm" label={$_("aiNotes.edit")} onclick={() => ((editing = n.id), (editText = n.text))}><Pencil /></IconButton>
					<IconButton size="sm" label={$_("aiNotes.delete")} disabled={busy} onclick={() => void edit(r, null)}><Trash2 /></IconButton>
				{/if}
			</span>
		</div>
	</li>
{/snippet}

{#snippet section(title: string, list: AiNoteRow_Serialize[], movable: boolean)}
	<div class="group">
		<h5>{title}<small>{list.length}</small></h5>
		<ul class="cards">
			{#each list as r, i (r.live.note.id)}{@render card(r, i, list, movable)}{/each}
		</ul>
	</div>
{/snippet}

<!-- 머리: 접기 · 제목 · 개수 · 도움말 · 추가 (M50-8: 대화마다 끄기 없음, 전역 설정을 따름) -->
<section class="notes">
	<div class="head">
		<button class="fold" aria-expanded={open} onclick={() => (open = !open)}>
			<ChevronRight class="chev" />
			<span class="title">{$_("aiNotes.heading")}</span>
			{#if view}<span class="count">{$_("aiNotes.count", { values: { n: rows.length } })}</span>{/if}
		</button>
		<HelpTip text={$_("aiNotes.hint")} />
		<span class="grow"></span>
		{#if plugins.on("translate")}
			<IconButton size="sm" label={memoryTranslate.show ? $_("memoryStory.showOriginal") : $_("memoryStory.translateBtn")} active={memoryTranslate.show} aria-pressed={memoryTranslate.show} onclick={() => memoryTranslate.toggle()}><Languages /></IconButton>
		{/if}
		{#if !hideAdd}<Button size="sm" variant="secondary" onclick={openAdd}>{#snippet icon()}<Plus />{/snippet}{$_("aiNotes.addOpen")}</Button>{/if}
	</div>
	{#if open}
	{#if pinned.length}{@render section($_("aiNotes.pinned"), pinned, false)}{/if}
	{#if manual.length}{@render section($_("aiNotes.manual"), manual, true)}{/if}
	{#each groups as g (g.kind)}
		{@render section($_(`aiNotes.kind.${g.kind}`), g.rows, false)}
	{:else}
		{#if view && !manual.length && !pinned.length}<p class="hint">{$_("aiNotes.empty")}</p>{/if}
	{/each}

	{#if view?.ended.length}
		<details class="sub">
			<summary>{$_("aiNotes.ended", { values: { n: view.ended.length } })}</summary>
			<ul class="cards">
				{#each view.ended as e (e.note.id)}
					<li class="note-card faded">
						<div class="badges">
							<Badge>{$_(`aiNotes.kind.${e.note.kind}`)}</Badge>
							<Badge tone={e.reason === "completed" ? "success" : e.reason === "failed" ? "danger" : e.reason === "moved" ? "info" : "neutral"}>{$_(`aiNotes.end.${e.reason}`)}</Badge>
							{#if e.into}<Badge>{$_("aiNotes.endedInto", { values: { key: e.into } })}</Badge>{/if}
							{#if e.memoryNodeId && e.reason !== "moved"}<Badge tone="info">{$_("aiNotes.inLongTerm")}</Badge>{/if}
						</div>
						<p class="text">{memoryTranslate.text(e.note.text)}</p>
						<div class="card-foot">
							<code class="ident">{e.note.kind}:{e.note.key}</code>
							{#if e.messageId && onopen}
								<IconButton size="sm" label={$_("aiNotes.goToMessage")} onclick={() => onopen(conv.id, e.messageId!)}><CornerDownRight /></IconButton>
							{/if}
						</div>
					</li>
				{/each}
			</ul>
		</details>
	{/if}

	{#if view?.dropped.length}
		<details class="sub">
			<summary>{$_("aiNotes.dropped", { values: { n: view.dropped.length } })}</summary>
			<ul class="cards">
				{#each view.dropped as d, i (`${d.messageId}:${i}`)}
					<li class="note-card faded">
						<div class="badges">
							<Badge tone="warning">{$_(`aiNotes.reason.${d.note.reason}`, { default: d.note.reason })}</Badge>
						</div>
						<p class="text">{d.note.text ? memoryTranslate.text(d.note.text) : "—"}</p>
						<div class="card-foot">
							<code class="ident">{d.note.kind ?? "?"}:{d.note.key}</code>
							{#if onopen}
								<IconButton size="sm" label={$_("aiNotes.goToMessage")} onclick={() => onopen(conv.id, d.messageId)}><CornerDownRight /></IconButton>
							{/if}
						</div>
					</li>
				{/each}
			</ul>
		</details>
	{/if}
	{/if}
</section>

<Dialog bind:open={adding} title={$_("aiNotes.addTitle")} description={$_("aiNotes.addDesc")} size="sm">
	<form
		id="ai-note-add"
		class="add"
		onsubmit={(e) => {
			e.preventDefault();
			void add();
		}}
	>
		<Field label={$_("aiNotes.kindLabel")} for="ai-note-kind">
			<Select id="ai-note-kind" bind:value={addKind} options={kindOptions} />
		</Field>
		<Field label={$_("aiNotes.keyLabel")} for="ai-note-key" hint={$_("aiNotes.keyHint")}>
			<Input id="ai-note-key" bind:value={addKey} placeholder={$_("aiNotes.keyPlaceholder")} />
		</Field>
		<Field label={$_("aiNotes.textLabel")} for="ai-note-text">
			<Textarea id="ai-note-text" bind:value={addText} autosize rows={3} placeholder={$_("aiNotes.textPlaceholder")} />
		</Field>
	</form>
	{#snippet footer()}
		<Button variant="ghost" onclick={() => (adding = false)}>{$_("aiNotes.cancel")}</Button>
		<Button variant="primary" type="submit" form="ai-note-add" disabled={!addText.trim()} loading={busy}>{$_("aiNotes.add")}</Button>
	{/snippet}
</Dialog>

<style>
	.notes {
		display: flex;
		flex-direction: column;
		gap: var(--space-3);
	}
	.head {
		display: flex;
		align-items: center;
		gap: var(--space-1);
		min-height: 32px;
	}
	.fold {
		display: inline-flex;
		align-items: center;
		gap: var(--space-2);
		padding: 0;
		border: none;
		background: none;
		color: var(--text);
		font: inherit;
		font-size: var(--text-sm);
		font-weight: 600;
		cursor: pointer;
	}
	.fold :global(.chev) {
		width: 14px;
		height: 14px;
		color: var(--text-faint);
		transition: transform var(--duration-fast) var(--ease);
	}
	.fold[aria-expanded="true"] :global(.chev) {
		transform: rotate(90deg);
	}
	.count {
		font-size: var(--text-xs);
		font-weight: 400;
		color: var(--text-muted);
	}
	.grow {
		flex: 1;
	}
	.hint {
		margin: 0;
		font-size: var(--text-xs);
		color: var(--text-muted);
	}
	.group {
		display: flex;
		flex-direction: column;
		gap: var(--space-2);
	}
	h5 {
		display: flex;
		align-items: baseline;
		gap: var(--space-1);
		margin: 0;
		font-size: var(--text-xs);
		font-weight: 600;
		color: var(--text-muted);
	}
	h5 small {
		font-weight: 400;
		color: var(--text-faint);
	}
	.cards {
		margin: 0;
		padding: 0;
		list-style: none;
		display: grid;
		grid-template-columns: repeat(auto-fill, minmax(15rem, 1fr));
		gap: var(--space-2);
	}
	.note-card {
		display: flex;
		flex-direction: column;
		gap: var(--space-1);
		min-width: 0;
		padding: var(--space-2) var(--space-3);
		border-radius: var(--radius-md);
		border: 1px solid var(--border);
		border-left: 3px solid var(--border-strong);
		background: var(--surface);
		box-shadow: var(--shadow-sm);
		font-size: var(--text-sm);
	}
	.note-card.kind-goal {
		border-left-color: var(--accent);
	}
	.note-card.kind-rule {
		border-left-color: var(--info);
	}
	.note-card.pinned {
		background: var(--accent-soft);
	}
	.note-card.out {
		opacity: 0.6;
	}
	.note-card.faded {
		box-shadow: none;
		border-left-width: 1px;
		background: var(--bg-sunken);
		color: var(--text-muted);
		font-size: var(--text-xs);
	}
	.card-head {
		display: flex;
		align-items: center;
		justify-content: space-between;
		gap: var(--space-1);
	}
	.badges {
		display: flex;
		flex-wrap: wrap;
		gap: var(--space-1);
		min-width: 0;
	}
	.text {
		margin: 0;
		overflow-wrap: anywhere;
		white-space: pre-wrap;
	}
	.card-foot {
		margin-top: auto;
		display: flex;
		align-items: center;
		justify-content: space-between;
		gap: var(--space-2);
		padding-top: var(--space-1);
		border-top: 1px solid var(--border);
	}
	.ident {
		min-width: 0;
		font-size: var(--text-xs);
		color: var(--text-faint);
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
	}
	.acts {
		display: flex;
		align-items: center;
		gap: 2px;
		flex-shrink: 0;
	}
	.sub summary {
		cursor: pointer;
		font-size: var(--text-xs);
		color: var(--text-muted);
		margin-bottom: var(--space-2);
	}
	.add {
		display: flex;
		flex-direction: column;
		gap: var(--space-3);
	}
</style>
