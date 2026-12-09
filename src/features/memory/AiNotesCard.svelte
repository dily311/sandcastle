<script lang="ts">
	// AI 메모 (M49): 답변을 쓰는 AI가 남긴 전환점·목표·규칙과 직접 쓴 메모. 메시지 meta.memoryNotes와 대화 meta.manualNotes를 모아 보여준다.
	// 고치기·지우기·고정·순서는 메모 id로. 고정은 종류+키에 걸려 AI가 같은 키를 다시 써도 이어진다. AI 호출 없음.
	import { _ } from "svelte-i18n";
	import { ArrowDown, ArrowUp, Check, CornerDownRight, Pencil, Pin, PinOff, Trash2, X } from "@lucide/svelte";
	import type { AiNoteRow_Serialize, AiNotesView_Serialize, NoteKind } from "$ipc/bindings";
	import { Button, IconButton, Input, Select, Switch } from "$shared/ui";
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
	let addKind = $state<NoteKind>("goal");
	let addKey = $state("");
	let addText = $state("");

	const off = $derived(!!(conv.meta as { memoryNotesOff?: boolean } | null)?.memoryNotesOff);
	const KINDS: NoteKind[] = ["goal", "rule", "turn"];
	const kindOptions = $derived(KINDS.map((k) => ({ value: k, label: $_(`aiNotes.kind.${k}`) })));
	const rows = $derived(view?.notes ?? []);
	// 직접 쓴 메모는 정한 차례로 먼저, AI 메모는 종류별로 (프롬프트 블록과 같은 차례)
	const manual = $derived(rows.filter((r) => r.live.order !== null).sort((a, b) => (a.live.order ?? 0) - (b.live.order ?? 0)));
	const groups = $derived(KINDS.map((k) => ({ kind: k, rows: rows.filter((r) => r.live.order === null && r.live.note.kind === k) })).filter((g) => g.rows.length));
	const count = $derived(rows.length);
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
	async function add() {
		await run(commands.addAiNote(conv.id, addKind, addKey, addText));
		addKey = "";
		addText = "";
	}
	async function setOff(on: boolean) {
		await library.patchMeta(conv.id, { memoryNotesOff: on ? null : true });
	}
</script>

{#snippet item(r: AiNoteRow_Serialize, i: number, list: AiNoteRow_Serialize[])}
	{@const n = r.live.note}
	<li class:out={!r.inBlock} title={r.inBlock ? undefined : $_("aiNotes.outOfBlock")}>
		{#if editing === n.id}
			<Input bind:value={editText} class="grow" aria-label={$_("aiNotes.editLabel")} />
			<IconButton size="sm" label={$_("aiNotes.save")} disabled={busy || !editText.trim()} onclick={() => void edit(r, editText)}><Check /></IconButton>
			<IconButton size="sm" label={$_("aiNotes.cancel")} onclick={() => (editing = null)}><X /></IconButton>
		{:else}
			<div class="body">
				<span class="text">{n.text}</span>
				<small class="meta">
					<code>{n.kind}:{n.key}</code>{" · "}{n.source === "user" ? $_("aiNotes.manual") : $_("aiNotes.ai")}{#if n.edited}{" · "}{$_("aiNotes.edited")}{/if}
					{#if r.live.pinned}<span class="badge">{$_("aiNotes.pinned")}</span>{/if}
					{#if r.similarTo}<span class="badge warn" title={`${$_("aiNotes.similarTitle")}\n— ${textOf(r.similarTo)}`}>{$_("aiNotes.similar")}</span>{/if}
				</small>
			</div>
			<span class="acts">
				{#if r.live.order !== null}
					<IconButton size="sm" label={$_("aiNotes.moveUp")} disabled={busy || i === 0} onclick={() => void move(r, true)}><ArrowUp /></IconButton>
					<IconButton size="sm" label={$_("aiNotes.moveDown")} disabled={busy || i === list.length - 1} onclick={() => void move(r, false)}><ArrowDown /></IconButton>
				{/if}
				{#if r.live.messageId && onopen}
					<IconButton size="sm" label={$_("aiNotes.goToMessage")} onclick={() => onopen(conv.id, r.live.messageId!)}><CornerDownRight /></IconButton>
				{/if}
				<IconButton size="sm" label={r.live.pinned ? $_("aiNotes.unpin") : $_("aiNotes.pin")} disabled={busy} onclick={() => void pin(r)}>
					{#if r.live.pinned}<PinOff />{:else}<Pin />{/if}
				</IconButton>
				<IconButton size="sm" label={$_("aiNotes.edit")} onclick={() => ((editing = n.id), (editText = n.text))}><Pencil /></IconButton>
				<IconButton size="sm" label={$_("aiNotes.delete")} disabled={busy} onclick={() => void edit(r, null)}><Trash2 /></IconButton>
			</span>
		{/if}
	</li>
{/snippet}

<details class="notes" bind:open>
	<summary>
		<span>{$_("aiNotes.heading")}</span>
		<small>{off ? $_("aiNotes.offHere") : view ? $_("aiNotes.count", { values: { n: count } }) : ""}</small>
	</summary>
	<p class="hint">{$_("aiNotes.hint")}</p>
	<label class="row">
		<span>{$_("aiNotes.onHere")}</span>
		<Switch checked={!off} label={$_("aiNotes.onHere")} hideLabel onchange={(v) => void setOff(v)} />
	</label>

	{#if manual.length}
		<section>
			<h4>{$_("aiNotes.manual")}</h4>
			<ul>
				{#each manual as r, i (r.live.note.id)}{@render item(r, i, manual)}{/each}
			</ul>
		</section>
	{/if}
	{#each groups as g (g.kind)}
		<section>
			<h4>{$_(`aiNotes.kind.${g.kind}`)}</h4>
			<ul>
				{#each g.rows as r, i (r.live.note.id)}{@render item(r, i, g.rows)}{/each}
			</ul>
		</section>
	{:else}
		{#if view && !manual.length}<p class="hint">{$_("aiNotes.empty")}</p>{/if}
	{/each}

	<form
		class="add"
		onsubmit={(e) => {
			e.preventDefault();
			void add();
		}}
	>
		<Select bind:value={addKind} options={kindOptions} aria-label={$_("aiNotes.kindLabel")} />
		<Input bind:value={addKey} placeholder={$_("aiNotes.keyPlaceholder")} aria-label={$_("aiNotes.keyLabel")} />
		<Input bind:value={addText} class="grow" placeholder={$_("aiNotes.textPlaceholder")} aria-label={$_("aiNotes.textLabel")} />
		<Button size="sm" type="submit" disabled={busy || !addText.trim()}>{$_("aiNotes.add")}</Button>
	</form>

	{#if view?.ended.length}
		<details class="sub">
			<summary>{$_("aiNotes.ended", { values: { n: view.ended.length } })}</summary>
			<ul>
				{#each view.ended as e (e.note.id)}
					<li>
						<div class="body">
							<span class="text">{e.note.text}</span>
							<small class="meta"
								>{$_(`aiNotes.end.${e.reason}`)}{#if e.into}{" "}{$_("aiNotes.endedInto", { values: { key: e.into } })}{/if}{" · "}<code>{e.note.kind}:{e.note.key}</code></small
							>
						</div>
						{#if e.messageId && onopen}
							<IconButton size="sm" label={$_("aiNotes.goToMessage")} onclick={() => onopen(conv.id, e.messageId!)}><CornerDownRight /></IconButton>
						{/if}
					</li>
				{/each}
			</ul>
		</details>
	{/if}

	{#if view?.dropped.length}
		<details class="sub">
			<summary>{$_("aiNotes.dropped", { values: { n: view.dropped.length } })}</summary>
			<ul>
				{#each view.dropped as d, i (`${d.messageId}:${i}`)}
					<li>
						<div class="body">
							<span class="text">{d.note.text || "—"}</span>
							<small class="meta">{$_(`aiNotes.reason.${d.note.reason}`, { default: d.note.reason })}{" · "}<code>{d.note.kind ?? "?"}:{d.note.key}</code></small>
						</div>
						{#if onopen}
							<IconButton size="sm" label={$_("aiNotes.goToMessage")} onclick={() => onopen(conv.id, d.messageId)}><CornerDownRight /></IconButton>
						{/if}
					</li>
				{/each}
			</ul>
		</details>
	{/if}
</details>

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
		gap: var(--space-2);
	}
	.hint {
		margin: 0;
		font-size: var(--text-xs);
		color: var(--text-muted);
	}
	.row {
		display: flex;
		justify-content: space-between;
		align-items: center;
		font-size: var(--text-xs);
		color: var(--text-muted);
	}
	h4 {
		margin: 0 0 var(--space-1);
		font-size: var(--text-xs);
		font-weight: 600;
		color: var(--text-muted);
	}
	ul {
		margin: 0;
		padding: 0;
		list-style: none;
		display: flex;
		flex-direction: column;
		gap: var(--space-1);
	}
	li {
		display: flex;
		align-items: flex-start;
		gap: var(--space-2);
		font-size: var(--text-sm);
		min-width: 0;
	}
	li.out {
		opacity: 0.5;
	}
	.body {
		flex: 1;
		min-width: 0;
		display: flex;
		flex-direction: column;
	}
	.text {
		overflow-wrap: anywhere;
	}
	.meta {
		font-size: var(--text-xs);
		color: var(--text-faint);
		overflow-wrap: anywhere;
	}
	code {
		font-size: inherit;
	}
	.acts {
		display: flex;
		flex-shrink: 0;
	}
	.add {
		display: flex;
		flex-wrap: wrap;
		gap: var(--space-1);
		align-items: center;
	}
	.add :global(.grow),
	li :global(.grow) {
		flex: 1;
		min-width: 8rem;
	}
	.badge {
		margin-left: var(--space-1);
		padding: 0 var(--space-1);
		border-radius: var(--radius-sm);
		background: var(--surface-2);
		color: var(--text-muted);
	}
	.badge.warn {
		background: var(--warning-soft);
		color: var(--warning);
	}
	.sub summary {
		font-size: var(--text-xs);
		color: var(--text-muted);
	}
	.sub ul {
		margin-top: var(--space-1);
	}
	.sub li {
		font-size: var(--text-xs);
		color: var(--text-muted);
	}
</style>
