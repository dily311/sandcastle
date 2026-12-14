<script lang="ts">
	import { _ } from "svelte-i18n";
	import { call, commands } from "$shared/ipc/client";
	import { Button, Dialog, Input, Spinner } from "$shared/ui";
	import type { UsedMemoryRow } from "./types";

	interface Props {
		open: boolean;
		storyId: string;
		seq: number | null;
		loading?: boolean;
		rows: UsedMemoryRow[];
		error?: string | null;
		onjump?: (seq: number) => void;
		onclose: () => void;
	}

	let {
		open,
		storyId,
		seq,
		loading = false,
		rows,
		error = null,
		onjump,
		onclose,
	}: Props = $props();

	let openMap = $state<Record<number, boolean>>({});
	let suppressedIds = $state<Record<string, boolean>>({});
	let editedTexts = $state<Record<string, string>>({});
	let editingId = $state<string | null>(null);
	let editDraft = $state("");
	let busyId = $state<string | null>(null);

	$effect(() => {
		if (!open) {
			openMap = {};
			suppressedIds = {};
			editedTexts = {};
			editingId = null;
			editDraft = "";
			return;
		}
		const next: Record<number, boolean> = {};
		for (let i = 0; i < rows.length; i++) {
			next[i] = true;
		}
		openMap = next;
	});

	function parseSeqId(id: string): number | null {
		if (!/^\d+$/.test(id)) return null;
		const n = Number(id);
		return Number.isInteger(n) && n > 0 ? n : null;
	}

	const MEMORY_TABLE_RE = /^(short_term_notes|episodes|arc_blocks|world_facts|character_beliefs|character_memories):(.+)$/;
	function parseMemoryRef(id: string): { table: string; itemId: string } | null {
		const m = MEMORY_TABLE_RE.exec(id);
		return m ? { table: m[1], itemId: m[2] } : null;
	}

	async function handleSuppress(id: string, table: string, itemId: string) {
		if (busyId) return;
		busyId = id;
		try {
			await call(commands.suppressMemoryItem(storyId, table, itemId));
			suppressedIds = { ...suppressedIds, [id]: true };
			if (editingId === id) editingId = null;
		} finally {
			busyId = null;
		}
	}

	function startEdit(id: string, current: string) {
		editingId = id;
		editDraft = current;
	}

	async function handleSaveEdit(id: string, table: string, itemId: string) {
		const trimmed = editDraft.trim();
		if (!trimmed || busyId) return;
		busyId = id;
		try {
			await call(commands.editMemoryItem(storyId, table, itemId, trimmed));
			editedTexts = { ...editedTexts, [id]: trimmed };
			editingId = null;
			editDraft = "";
		} finally {
			busyId = null;
		}
	}
</script>

<Dialog
	{open}
	title={$_("memory.used.title")}
	description={seq !== null ? $_("memory.used.desc", { values: { seq } }) : undefined}
	size="lg"
	{onclose}
>
	{#if loading}
		<div class="loading"><Spinner /></div>
	{:else if error}
		<p class="ptotal is-error" role="alert">{error}</p>
	{:else if rows.length > 0}
		<p class="ptotal">{$_("memory.used.summary", { values: { count: rows.length } })}</p>
		<ol class="plist">
			{#each rows as row, i (`${row.id}:${i}`)}
				{@const jumpSeq = parseSeqId(row.id)}
				{@const memRef = parseMemoryRef(row.id)}
				{@const isSuppressed = !!suppressedIds[row.id]}
				{@const displayText = editedTexts[row.id] ?? row.text}
				<li>
					<details
						class="prole"
						open={!!openMap[i]}
						ontoggle={(e) => {
							const isOpen = e.currentTarget.open;
							if (!!openMap[i] !== isOpen) openMap[i] = isOpen;
						}}
					>
						<summary>
							<b>{row.label}</b>
							<span class="psrc">{row.reason}</span>
							{#if isSuppressed}<span class="psrc">숨김됨</span>{/if}
							{#if jumpSeq !== null && onjump}
								<button
									type="button"
									class="pjump"
									aria-label={$_("memory.used.jumpAria", { values: { seq: jumpSeq } })}
									onclick={(e) => {
										e.preventDefault();
										e.stopPropagation();
										onjump(jumpSeq);
										onclose();
									}}
								>
									#{jumpSeq}
								</button>
							{/if}
						</summary>
						{#if openMap[i]}
							{#if editingId === row.id && memRef}
								<div class="edit-box">
									<Input bind:value={editDraft} />
									<div class="row-actions">
										<Button size="sm" variant="primary" disabled={busyId === row.id} onclick={() => void handleSaveEdit(row.id, memRef.table, memRef.itemId)}>
											저장
										</Button>
										<Button size="sm" variant="ghost" onclick={() => (editingId = null)}>
											취소
										</Button>
									</div>
								</div>
							{:else}
								<pre class:is-suppressed={isSuppressed}>{displayText}</pre>
								{#if memRef && !isSuppressed}
									<div class="row-actions">
										<Button size="sm" variant="ghost" disabled={busyId === row.id} onclick={() => startEdit(row.id, displayText)}>
											수정
										</Button>
										<Button size="sm" variant="ghost" disabled={busyId === row.id} onclick={() => void handleSuppress(row.id, memRef.table, memRef.itemId)}>
											숨기기
										</Button>
									</div>
								{/if}
							{/if}
						{/if}
					</details>
				</li>
			{/each}
		</ol>
	{:else if open}
		<p class="ptotal">{$_("memory.used.empty")}</p>
	{/if}
</Dialog>

<style>
	.loading {
		display: flex;
		justify-content: center;
		padding: var(--space-8) 0;
	}
	.ptotal {
		font-size: var(--text-sm);
		color: var(--text-muted);
		margin-bottom: var(--space-3);
	}
	.ptotal.is-error {
		color: var(--danger);
	}
	.plist {
		list-style: none;
		margin: 0;
		padding: 0;
		display: flex;
		flex-direction: column;
		gap: var(--space-3);
	}
	.plist > li {
		min-width: 0;
	}
	.prole {
		min-width: 0;
		font-size: var(--text-xs);
		color: var(--text-muted);
	}
	.prole summary {
		cursor: pointer;
	}
	.prole summary > b {
		margin-right: var(--space-2);
		color: var(--text);
	}
	.psrc {
		display: inline-block;
		padding: 1px 6px;
		border-radius: var(--radius-sm);
		background: var(--bg-sunken);
		border: 1px solid var(--border);
		color: var(--text-muted);
		font-size: 11px;
		line-height: 1.4;
	}
	.pjump {
		margin-left: var(--space-2);
		padding: 1px 6px;
		border: none;
		border-radius: var(--radius-xs);
		background: var(--accent-soft);
		color: var(--accent-text);
		font: inherit;
		font-size: 11px;
		font-weight: 600;
		font-variant-numeric: tabular-nums;
		cursor: pointer;
	}
	.pjump:hover {
		background: var(--accent-soft-hover);
	}
	.plist pre {
		margin: var(--space-1) 0 0;
		padding: var(--space-2) var(--space-3);
		border-radius: var(--radius-sm);
		background: var(--bg-sunken);
		font-family: var(--font-mono);
		font-size: 12px;
		color: var(--text);
		white-space: pre-wrap;
		overflow-wrap: anywhere;
		max-height: 320px;
		overflow: auto;
	}
	.plist pre.is-suppressed {
		opacity: 0.5;
		text-decoration: line-through;
	}
	.edit-box {
		margin-top: var(--space-1);
		display: flex;
		flex-direction: column;
		gap: var(--space-1);
	}
	.row-actions {
		margin-top: var(--space-1);
		display: flex;
		justify-content: flex-end;
		gap: var(--space-1);
	}
</style>
