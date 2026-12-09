<script lang="ts">
	// AI 메모 (M49-7): 답변을 쓰는 AI가 남긴 전환점·목표·규칙. 메시지 meta.memoryNotes와 대화 meta.manualNotes를 모아 보여준다.
	// 고치기·지우기는 그 메시지(지금 스와이프)의 메모를, 직접 더한 것은 대화에 남는다. AI 호출 없음.
	import { _ } from "svelte-i18n";
	import { Check, CornerDownRight, Pencil, Trash2, X } from "@lucide/svelte";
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
	const groups = $derived(KINDS.map((k) => ({ kind: k, rows: (view?.notes ?? []).filter((r) => r.note.kind === k) })).filter((g) => g.rows.length));
	const count = $derived(view?.notes.length ?? 0);

	async function load() {
		view = await call(commands.listAiNotes(conv.id), { ...src, silent: true }).catch(() => view);
	}
	$effect(() => {
		void reloadKey;
		void conv.id;
		void load(); // 접혀 있어도 개수를 보여 줌 (DB 읽기 한 번, AI 호출 없음)
	});

	const idOf = (r: AiNoteRow_Serialize, i: number) => `${r.note.messageId ?? r.note.manualId}:${r.note.kind}:${r.note.key}:${i}`;

	async function edit(r: AiNoteRow_Serialize, text: string | null) {
		busy = true;
		try {
			view = await call(commands.editAiNote(conv.id, r.note.messageId, r.note.manualId, r.note.kind, r.note.key, text), src);
			editing = null;
		} finally {
			busy = false;
		}
	}
	async function add() {
		busy = true;
		try {
			view = await call(commands.addAiNote(conv.id, addKind, addKey, addText), src);
			addKey = "";
			addText = "";
		} finally {
			busy = false;
		}
	}
	async function setOff(on: boolean) {
		await library.patchMeta(conv.id, { memoryNotesOff: on ? null : true });
	}
</script>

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

	{#each groups as g (g.kind)}
		<section>
			<h4>{$_(`aiNotes.kind.${g.kind}`)}</h4>
			<ul>
				{#each g.rows as r, i (idOf(r, i))}
					{@const id = idOf(r, i)}
					<li class:out={!r.inBlock} title={r.inBlock ? undefined : $_("aiNotes.outOfBlock")}>
						{#if editing === id}
							<Input bind:value={editText} class="grow" aria-label={$_("aiNotes.editLabel")} />
							<IconButton size="sm" label={$_("aiNotes.save")} disabled={busy || !editText.trim()} onclick={() => void edit(r, editText)}><Check /></IconButton>
							<IconButton size="sm" label={$_("aiNotes.cancel")} onclick={() => (editing = null)}><X /></IconButton>
						{:else}
							<div class="body">
								<span class="text">{r.note.text}</span>
								<small class="meta"><code>{r.note.key}</code>{#if r.note.manualId}{" · "}{$_("aiNotes.manual")}{/if}</small>
							</div>
							<span class="acts">
								{#if r.note.messageId && onopen}
									<IconButton size="sm" label={$_("aiNotes.goToMessage")} onclick={() => onopen(conv.id, r.note.messageId!)}><CornerDownRight /></IconButton>
								{/if}
								<IconButton size="sm" label={$_("aiNotes.edit")} onclick={() => ((editing = id), (editText = r.note.text))}><Pencil /></IconButton>
								<IconButton size="sm" label={$_("aiNotes.delete")} disabled={busy} onclick={() => void edit(r, null)}><Trash2 /></IconButton>
							</span>
						{/if}
					</li>
				{/each}
			</ul>
		</section>
	{:else}
		{#if view}<p class="hint">{$_("aiNotes.empty")}</p>{/if}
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
		<Button size="sm" type="submit" disabled={busy || !addText.trim() || (addKind !== "turn" && !addKey.trim())}>{$_("aiNotes.add")}</Button>
	</form>

	{#if view?.dropped.length}
		<details class="dropped">
			<summary>{$_("aiNotes.dropped", { values: { n: view.dropped.length } })}</summary>
			<ul>
				{#each view.dropped as d, i (`${d.messageId}:${i}`)}
					<li>
						<div class="body">
							<span class="text">{d.note.text || "—"}</span>
							<small class="meta">{$_(`aiNotes.reason.${d.note.reason}`, { default: d.note.reason })}{" · "}<code>{d.note.kind ?? "?"}|{d.note.key}</code></small>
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
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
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
	.dropped summary {
		font-size: var(--text-xs);
		color: var(--text-muted);
	}
	.dropped ul {
		margin-top: var(--space-1);
	}
	.dropped li {
		font-size: var(--text-xs);
		color: var(--text-muted);
	}
</style>
