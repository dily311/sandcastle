<script lang="ts">
	// AI 메모 (M49): 답변을 쓰는 AI가 남긴 전환점·목표·규칙과 직접 쓴 메모를 카드로. 메시지 meta.memoryNotes와 대화 meta.manualNotes를 모아 보여준다.
	// 고치기·지우기·고정·순서는 메모 id로. 고정은 찾기 쉽게 위로 모으는 표시일 뿐(종류+키에 걸려 같은 키를 다시 써도 이어짐). AI 호출 없음.
	import { _ } from "svelte-i18n";
	import { ArrowDown, ArrowUp, Check, CornerDownRight, Pencil, Pin, PinOff, Plus, Trash2, X } from "@lucide/svelte";
	import type { AiNoteRow_Serialize, AiNotesView_Serialize, NoteKind } from "$ipc/bindings";
	import { Badge, Button, Dialog, Field, IconButton, Input, Select, Switch, Textarea } from "$shared/ui";
	import { call, commands } from "$shared/ipc/client";
	import { library, type Conversation } from "$features/character/library.svelte";

	let {
		conv,
		reloadKey = "",
		onopen,
	}: { conv: Conversation; reloadKey?: string | number; onopen?: (conversationId: string, messageId: string) => void } = $props();

	const src = { source: "memory" };
	let open = $state(false);
	let view = $state<AiNotesView_Serialize | null>(null);
	let busy = $state(false);
	let editing = $state<string | null>(null);
	let editText = $state("");
	let adding = $state(false);
	let addKind = $state<NoteKind>("goal");
	let addKey = $state("");
	let addText = $state("");

	const off = $derived(!!(conv.meta as { memoryNotesOff?: boolean } | null)?.memoryNotesOff);
	const KINDS: NoteKind[] = ["goal", "rule", "turn"];
	const kindOptions = $derived(KINDS.map((k) => ({ value: k, label: $_(`aiNotes.kind.${k}`) })));
	const rows = $derived(view?.notes ?? []);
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
	function openAdd() {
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
	async function setOff(on: boolean) {
		await library.patchMeta(conv.id, { memoryNotesOff: on ? null : true });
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
			<p class="text">{n.text}</p>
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
	<section>
		<h4>{title} <small>{list.length}</small></h4>
		<ul class="cards">
			{#each list as r, i (r.live.note.id)}{@render card(r, i, list, movable)}{/each}
		</ul>
	</section>
{/snippet}

<details class="notes" bind:open>
	<summary>
		<span>{$_("aiNotes.heading")}</span>
		<small>{off ? $_("aiNotes.offHere") : view ? $_("aiNotes.count", { values: { n: rows.length } }) : ""}</small>
	</summary>
	<p class="hint">{$_("aiNotes.hint")}</p>
	<div class="bar">
		<label class="row">
			<Switch checked={!off} label={$_("aiNotes.onHere")} hideLabel onchange={(v) => void setOff(v)} />
			<span>{$_("aiNotes.onHere")}</span>
		</label>
		<Button size="sm" onclick={openAdd}><Plus size={14} />{$_("aiNotes.addOpen")}</Button>
	</div>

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
							<Badge tone={e.reason === "completed" ? "success" : e.reason === "failed" ? "danger" : "neutral"}>{$_(`aiNotes.end.${e.reason}`)}</Badge>
							{#if e.into}<Badge>{$_("aiNotes.endedInto", { values: { key: e.into } })}</Badge>{/if}
						</div>
						<p class="text">{e.note.text}</p>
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
						<p class="text">{d.note.text || "—"}</p>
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
</details>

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
	.notes summary {
		cursor: pointer;
		display: flex;
		gap: var(--space-2);
		align-items: baseline;
		font-size: var(--text-sm);
		list-style: none;
	}
	.notes summary::-webkit-details-marker {
		display: none;
	}
	.notes > summary::before {
		content: "▸";
		color: var(--text-faint);
		transition: transform 0.15s;
	}
	.notes[open] > summary::before {
		transform: rotate(90deg);
	}
	.notes summary small {
		color: var(--text-muted);
		font-size: var(--text-xs);
	}
	.notes[open] {
		display: flex;
		flex-direction: column;
		gap: var(--space-3);
	}
	.hint {
		margin: 0;
		font-size: var(--text-xs);
		color: var(--text-muted);
	}
	.bar {
		display: flex;
		justify-content: space-between;
		align-items: center;
		gap: var(--space-2);
		flex-wrap: wrap;
	}
	.row {
		display: flex;
		align-items: center;
		gap: var(--space-2);
		font-size: var(--text-xs);
		color: var(--text-muted);
	}
	h4 {
		margin: 0 0 var(--space-2);
		font-size: var(--text-xs);
		font-weight: 600;
		color: var(--text-muted);
	}
	h4 small {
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
		align-items: flex-start;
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
