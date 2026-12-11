<script lang="ts">
	import { _ } from "svelte-i18n";
	// 빠른 답장 검색 목록 (5-E-20-5-5): 버튼 줄의 "모두 보기"와 오른쪽 패널 "빠른 답장" 탭이 같이 쓴다.
	// 전역 / 프리셋 전용 / 캐릭터 전용 범위별로 구분하여 보여 주고, 세트 가져오기·내보내기·버튼 추가·편집·삭제·순서 이동 지원
	import { onMount } from "svelte";
	import { ChevronRight, Download, GripVertical, Pencil, Play, Plus, Search, Trash2, Upload } from "@lucide/svelte";
	import { Button, Dialog, Field, IconButton, Input, Switch, Textarea } from "$shared/ui";
	import { Sortable, moveItem } from "$shared/dnd/sortable.svelte";
	import { localizeImportWarning } from "$lib/utils/backendI18n";
	import { call, commands } from "$shared/ipc/client";
	import { ImportConflictBatch, resolveImportConflict } from "$shared/importConflict";
	import { pickFiles, JSON_FILES } from "$shared/ipc/dialog";
	import { confirmAction } from "$shared/stores/confirm.svelte";
	import { toasts } from "$shared/stores/toast.svelte";
	import type { Conversation } from "$features/character/library.svelte";
	import type { ChatSession } from "$features/character/session.svelte";
	import { buttonsOf, exportQuickReplySetFile, newId, QR_SCOPES, quickReplies, runQuickReply, setsInScope, toggleForConv, toInput, type QuickButton, type QuickReply, type QuickReplySet, type Scope } from "./quickReply.svelte";
	import { slashRuns } from "./running.svelte";

	interface Props {
		session: ChatSession;
		conv: Conversation | undefined;
		getDraft: () => string;
		setDraft: (v: string) => void;
		/** 처음에 검색칸에 커서 */
		autofocus?: boolean;
		enabledOnly?: boolean;
		/** 입력창 위의 "모두 보기": 제목 버튼만 보여 바로 실행 */
		picker?: boolean;
		/** 하나 누른 뒤 (펼친 목록 닫기 등) */
		onran?: () => void;
	}
	let { session, conv, getDraft, setDraft, autofocus = false, enabledOnly = false, picker = false, onran }: Props = $props();

	onMount(() => void quickReplies.load());
	let query = $state("");
	let input: HTMLInputElement | undefined = $state();
	$effect(() => {
		if (autofocus) input?.focus();
	});
	const sets = $derived(setsInScope(conv).filter((set) => !enabledOnly || set.enabled));
	const groups = $derived(
		sets
			.map((set) => ({ set, on: set.enabled, buttons: buttonsOf([set], query) }))
			.filter((g) => !query.trim() || g.buttons.length),
	);
	const scopeLabel = (scope: string) =>
		scope === "global" ? $_("extraTools.qrScopeGlobal") : scope === "preset" ? $_("extraTools.qrScopePreset") : $_("extraTools.qrScopeChar");
	const scopeSections = $derived(
		QR_SCOPES.map((scope) => ({
			scope,
			title: scopeLabel(scope),
			groups: groups.filter((g) => g.set.scope === scope),
		})).filter((sec) => sec.groups.length > 0),
	);
	const found = $derived(groups.reduce((n, g) => n + (g.on ? g.buttons.length : 0), 0));
	let running = $state(false);
	const canReorder = $derived(!query.trim());

	async function press(b: QuickButton) {
		if (running || session.busy || (!!conv && slashRuns.isRunning(conv.id))) return;
		running = true;
		try {
			await runQuickReply(b.q, b.set, session, { get: getDraft, set: setDraft });
			onran?.();
		} finally {
			running = false;
		}
	}

	// ---- 세트 추가 / 가져오기 / 내보내기 ----
	function targetScope(): { scope: Scope; scopeId: string | null } {
		if (conv?.characterId) return { scope: "character", scopeId: conv.characterId };
		return { scope: "global", scopeId: null };
	}
	async function addSet() {
		const { scope, scopeId } = targetScope();
		const q: QuickReply = { id: newId(), label: "", message: "", hidden: false };
		const saved = await quickReplies.save({
			id: null,
			name: $_("settings.quickReplySec.newSetName"),
			scope,
			scopeId,
			enabled: true,
			autoSend: false,
			items: [q],
			sortOrder: quickReplies.sets.length,
		});
		startEdit(saved, saved.items[0] ?? q);
	}
	async function importSets() {
		const paths = await pickFiles([JSON_FILES], true);
		if (!paths.length) return;
		const { scope, scopeId } = targetScope();
		await quickReplies.load();
		const [inputs, warnings] = await call(commands.readQuickReplyFiles(paths), { source: "slash" });
		const batch = new ImportConflictBatch(inputs.length);
		let importedSets = 0;
		let importedButtons = 0;
		for (let i = 0; i < inputs.length; i++) {
			const item = inputs[i];
			const existing = quickReplies.sets.find((s) => s.scope === scope && (scope === "global" || s.scopeId === scopeId) && s.name === item.name);
			let targetId: string | null = null;
			let sortOrder = quickReplies.sets.length;
			if (existing) {
				const choice = await resolveImportConflict({ kind: "quickReply", names: [item.name], batch, remaining: inputs.length - i - 1 });
				if (choice === "skip") continue;
				if (choice === "overwrite") {
					targetId = existing.id;
					sortOrder = existing.sortOrder;
				}
			}
			await quickReplies.save({ ...item, id: targetId, scope, scopeId, sortOrder });
			importedSets++;
			importedButtons += item.items.length;
		}
		if (importedSets) toasts.success($_("settings.quickReplySec.importedToast", { values: { sets: importedSets, buttons: importedButtons } }));
		if (warnings.length) toasts.info(warnings.map(localizeImportWarning).join(" · "));
	}
	async function exportSet(set: QuickReplySet) {
		if (await exportQuickReplySetFile(set)) {
			toasts.success($_("extraTools.qrExportedToast", { values: { name: set.name || $_("extraTools.qrUnnamedSet") } }));
		}
	}

	// ---- 순서 이동 (드래그 + 위/아래 버튼) ----
	async function reorderSet(set: QuickReplySet, fromId: string, toId: string) {
		const snap = structuredClone($state.snapshot(set)) as QuickReplySet;
		const from = snap.items.findIndex((x) => x.id === fromId);
		const to = snap.items.findIndex((x) => x.id === toId);
		if (from < 0 || to < 0 || from === to) return;
		snap.items = moveItem(snap.items, from, to);
		await quickReplies.save(toInput(snap));
	}
	const sorters = new Map<string, Sortable>();
	// 템플릿에서 부르므로 상태를 바꾸지 않는다 (state_unsafe_mutation). 켜기·끄기는 아래 $effect에서
	function sorterFor(set: QuickReplySet) {
		let s = sorters.get(set.id);
		if (!s) {
			s = new Sortable((from, to) => {
				const curSet = quickReplies.sets.find((x) => x.id === set.id);
				if (!curSet) return;
				const curBtns = buttonsOf([curSet], query);
				const a = curBtns[from]?.q.id;
				const b = curBtns[to]?.q.id;
				if (a && b) void reorderSet(curSet, a, b);
			});
			sorters.set(set.id, s);
		}
		return s;
	}
	$effect(() => {
		for (const g of groups) sorterFor(g.set).enabled = canReorder && g.buttons.length > 1;
	});

	// ---- 편집 / 버튼 추가 다이얼로그 ----
	let editOpen = $state(false);
	let editing = $state<{ setId: string; itemId: string; isNew?: boolean; label: string; message: string; hidden: boolean } | null>(null);
	function startEdit(set: QuickReplySet, q: QuickReply) {
		editing = { setId: set.id, itemId: q.id, label: q.label, message: q.message, hidden: q.hidden };
		editOpen = true;
	}
	function startAddItem(set: QuickReplySet) {
		editing = { setId: set.id, itemId: newId(), isNew: true, label: "", message: "", hidden: false };
		editOpen = true;
	}
	async function saveEdit() {
		if (!editing) return;
		const set = quickReplies.sets.find((x) => x.id === editing!.setId);
		if (!set) return;
		const snap = structuredClone($state.snapshot(set)) as QuickReplySet;
		if (editing.isNew) {
			if (!editing.label.trim() && !editing.message.trim()) {
				editOpen = false;
				return;
			}
			snap.items.push({ id: editing.itemId, label: editing.label, message: editing.message, hidden: editing.hidden });
		} else {
			const target = snap.items.find((x) => x.id === editing!.itemId);
			if (!target) return;
			target.label = editing.label;
			target.message = editing.message;
			target.hidden = editing.hidden;
		}
		await quickReplies.save(toInput(snap));
		editOpen = false;
	}

	// ---- 삭제 ----
	async function removeItem(set: QuickReplySet, q: QuickReply) {
		const name = q.label.trim() || q.message.slice(0, 16) || $_("extraTools.qrToolbarAria");
		if (!(await confirmAction({ title: $_("extraTools.qrDeleteTitle"), message: $_("extraTools.qrDeleteMsg", { values: { name, set: set.name } }), confirmLabel: $_("common.delete"), danger: true }))) return;
		const snap = structuredClone($state.snapshot(set)) as QuickReplySet;
		snap.items = snap.items.filter((x) => x.id !== q.id);
		await quickReplies.save(toInput(snap));
	}
</script>

<div class="qr-list" class:picker>
	<div class="qr-top">
		<label class="search">
			<Search />
			<input bind:this={input} bind:value={query} type="search" placeholder={$_("extraTools.qrSearchPlaceholder")} aria-label={$_("extraTools.qrSearchPlaceholder")} />
			{#if query.trim()}<small>{$_("extraTools.qrFoundCount", { values: { count: found } })}</small>{/if}
		</label>
		{#if !picker}
			<div class="top-acts">
				<Button size="sm" variant="ghost" onclick={importSets}>{#snippet icon()}<Download />{/snippet}{$_("extraTools.qrImportBtn")}</Button>
				<Button size="sm" variant="ghost" onclick={addSet}>{#snippet icon()}<Plus />{/snippet}{$_("extraTools.qrAddSetBtn")}</Button>
			</div>
		{/if}
	</div>
	{#if !sets.length}
		<p class="none">{$_("extraTools.qrNoSets")}</p>
	{:else if !groups.length}
		<p class="none">{$_("extraTools.qrNoMatches")}</p>
	{/if}
	{#if picker}
		<div class="picker-pills">
			{#each scopeSections as sec (sec.scope)}
				{#each sec.groups as g (g.set.id)}
					{#each g.buttons as b (b.q.id)}
						{@const busy = running || session.busy || (!!conv && slashRuns.isRunning(conv.id))}
						<button type="button" class="pick-item" title={b.q.label.trim() || $_("extraTools.qrUnnamedButton")} disabled={busy} onclick={() => press(b)}>{b.q.label.trim() || $_("extraTools.qrUnnamedButton")}</button>
					{/each}
				{/each}
			{/each}
		</div>
	{:else}
		{#each scopeSections as sec (sec.scope)}
			<div class="scope-sec">
				<span class="scope-title">{sec.title}</span>
				{#each sec.groups as g (g.set.id)}
					{@const sort = sorterFor(g.set)}
					<details class="qr-group" class:off={!g.on} open>
						<summary class="qr-head">
							<ChevronRight class="caret" />
							<b>{g.set.name || $_("extraTools.qrUnnamedSet")}</b>
							<small>{g.buttons.length}</small>
							<!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
							<span class="head-sw" onclick={(e) => e.stopPropagation()}>
								<IconButton size="sm" label={$_("extraTools.qrExportSetAria", { values: { name: g.set.name || $_("extraTools.qrUnnamedSet") } })} onclick={() => exportSet(g.set)}><Upload /></IconButton>
								<Switch checked={g.on} label={$_("extraTools.qrToggleSetAria", { values: { name: g.set.name } })} hideLabel onchange={(checked) => conv && void toggleForConv(g.set.id, checked)} />
							</span>
						</summary>
						{#if g.on}
							<ul class="qr-items">
								{#each g.buttons as b, i (b.q.id)}
									{@const busy = running || session.busy || (!!conv && slashRuns.isRunning(conv.id))}
									<li {...sort.item(i)} class:dragging={sort.from === i} class:over={sort.over === i && sort.from !== i}>
										{#if canReorder}
										<span class="grip" aria-hidden="true" title={$_("extraTools.qrDragHint")} {...sort.handle(i)}><GripVertical /></span>
										{/if}
										<div class="info" title={b.q.message}>
											<span class="label">{b.q.label.trim() || b.q.message.slice(0, 16)}</span>
											<span class="msg">{b.q.message}</span>
										</div>
										<div class="acts">
											<IconButton size="sm" label={$_("extraTools.qrEditItemAria", { values: { name: b.q.label || $_("extraTools.qrToolbarAria") } })} onclick={() => startEdit(g.set, b.q)}><Pencil /></IconButton>
											<IconButton size="sm" variant="danger" label={$_("extraTools.qrDeleteItemAria", { values: { name: b.q.label || $_("extraTools.qrToolbarAria") } })} onclick={() => removeItem(g.set, b.q)}><Trash2 /></IconButton>
											<IconButton size="sm" variant="soft" label={$_("extraTools.qrRunItemAria", { values: { name: b.q.label || $_("extraTools.qrToolbarAria") } })} disabled={busy} onclick={() => press(b)}><Play /></IconButton>
									</div>
									</li>
								{/each}
								{#if canReorder}
									<li class="add-row">
										<Button size="sm" variant="ghost" onclick={() => startAddItem(g.set)}>{#snippet icon()}<Plus />{/snippet}{$_("extraTools.qrAddButtonBtn")}</Button>
									</li>
								{/if}
							</ul>
						{/if}
					</details>
				{/each}
			</div>
		{/each}
	{/if}
</div>

<Dialog bind:open={editOpen} title={$_("extraTools.qrEditTitle")} size="sm">
	{#if editing}
		<div class="edit-form">
			<Field label={$_("extraTools.qrNameField")}><Input bind:value={editing.label} placeholder={$_("extraTools.qrNamePlaceholder")} /></Field>
			<Field label={$_("extraTools.qrContentField")} hint={$_("extraTools.qrContentHint")}>
				<Textarea bind:value={editing.message} rows={4} autosize maxRows={14} mono placeholder={$_("extraTools.qrContentPlaceholder")} />
			</Field>
			<Switch checked={!editing.hidden} label={$_("extraTools.qrShowInBar")} onchange={(v) => editing && (editing.hidden = !v)} />
		</div>
	{/if}
	{#snippet footer()}
		<Button variant="ghost" onclick={() => (editOpen = false)}>{$_("common.cancel")}</Button>
		<Button variant="primary" onclick={saveEdit}>{$_("common.save")}</Button>
	{/snippet}
</Dialog>

<style>
	.qr-list {
		display: flex;
		flex-direction: column;
		gap: var(--space-3);
	}
	.picker-pills {
		display: flex;
		flex-wrap: wrap;
		align-items: center;
		gap: var(--space-2);
	}
	.qr-top {
		display: flex;
		flex-direction: column;
		gap: var(--space-2);
	}
	.top-acts {
		display: flex;
		align-items: center;
		justify-content: flex-end;
		gap: var(--space-1);
	}
	.scope-sec {
		display: flex;
		flex-direction: column;
		gap: var(--space-2);
	}
	.scope-title {
		font-size: var(--text-xs);
		font-weight: 600;
		color: var(--text-muted);
		padding: 0 2px;
	}
	.search {
		display: flex;
		align-items: center;
		gap: var(--space-2);
		padding: 6px 10px;
		border: 1px solid var(--border);
		border-radius: var(--radius-md);
		background: var(--surface);
	}
	.search:focus-within {
		border-color: var(--accent);
	}
	.search :global(svg) {
		width: 14px;
		height: 14px;
		color: var(--text-faint);
	}
	.search input {
		flex: 1;
		min-width: 0;
		border: none;
		background: none;
		color: var(--text);
		font: inherit;
		font-size: var(--text-sm);
		outline: none;
	}
	.search small {
		color: var(--text-faint);
		font-size: var(--text-xs);
	}
	.none {
		margin: 0;
		font-size: var(--text-sm);
		color: var(--text-faint);
	}
	.qr-group {
		border: 1px solid var(--border);
		border-radius: var(--radius-md);
		background: var(--surface);
		overflow: hidden;
	}
	.qr-head {
		display: flex;
		align-items: center;
		gap: 6px;
		padding: 6px 8px;
		font-size: var(--text-xs);
		cursor: pointer;
		list-style: none;
		user-select: none;
		background: var(--surface-2);
	}
	.qr-head::-webkit-details-marker {
		display: none;
	}
	.qr-head:hover {
		background: var(--surface-hover);
	}
	.qr-head:focus-visible {
		outline-offset: -2px;
	}
	.qr-head :global(.caret) {
		flex: none;
		width: 14px;
		height: 14px;
		color: var(--text-muted);
		transition: transform var(--duration-fast) var(--ease);
	}
	.qr-group[open] > .qr-head :global(.caret) {
		transform: rotate(90deg);
	}
	.qr-head b {
		flex: 1;
		min-width: 0;
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
		font-size: var(--text-sm);
	}
	.qr-head small {
		flex: none;
		color: var(--text-faint);
		font-size: var(--text-xs);
	}
	.head-sw {
		flex: none;
		display: inline-flex;
		align-items: center;
		gap: 4px;
	}
	.head-sw :global(.icon-btn) {
		width: 24px;
		height: 24px;
	}
	.head-sw :global(.icon-btn svg) {
		width: 13px;
		height: 13px;
	}
	.qr-group.off .qr-head b {
		color: var(--text-faint);
	}
	.qr-items {
		list-style: none;
		margin: 0;
		padding: 4px;
		border-top: 1px solid var(--border);
		display: flex;
		flex-direction: column;
		gap: 2px;
	}
	.qr-items li {
		display: flex;
		align-items: center;
		gap: 4px;
		padding: 4px 4px 4px 2px;
		border-radius: var(--radius-sm);
		transition: background var(--duration-fast) var(--ease);
	}
	.qr-items li:not(.add-row):hover {
		background: var(--surface-hover);
	}
	.qr-items li.add-row {
		padding: 2px;
	}
	.pick-item {
		flex: 0 1 auto;
		min-width: 0;
		max-width: min(100%, 14em);
		padding: 4px 12px;
		border: 1px solid var(--border);
		border-radius: 999px;
		background: var(--surface);
		color: var(--text);
		font: inherit;
		font-size: var(--text-sm);
		text-align: left;
		white-space: nowrap;
		overflow: hidden;
		text-overflow: ellipsis;
		cursor: pointer;
	}
	.pick-item:hover:not(:disabled) {
		border-color: var(--accent);
		background: var(--surface-hover);
	}
	.pick-item:focus-visible {
		outline: 2px solid var(--accent);
		outline-offset: 2px;
	}
	.pick-item:disabled {
		color: var(--text-faint);
		opacity: 0.5;
		cursor: default;
	}
	.qr-items li.dragging {
		opacity: 0.4;
	}
	.qr-items li.over {
		box-shadow: inset 0 2px 0 var(--accent);
	}
	.grip {
		flex: none;
		display: grid;
		place-items: center;
		color: var(--text-faint);
		cursor: grab;
		padding: 2px;
	}
	.grip :global(svg) {
		width: 14px;
		height: 14px;
	}
	.info {
		flex: 1;
		min-width: 0;
		display: flex;
		flex-direction: column;
		gap: 1px;
	}
	.label {
		font-size: var(--text-sm);
		font-weight: 600;
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
	}
	.msg {
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
		font-size: var(--text-xs);
		color: var(--text-faint);
	}
	.acts {
		flex: none;
		display: inline-flex;
		align-items: center;
		gap: 1px;
	}
	.acts :global(.icon-btn) {
		width: 24px;
		height: 24px;
	}
	.acts :global(.icon-btn svg) {
		width: 13px;
		height: 13px;
	}
	.edit-form {
		display: flex;
		flex-direction: column;
		gap: var(--space-3);
	}
</style>
