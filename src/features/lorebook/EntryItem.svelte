<script lang="ts">
	import { _ } from "svelte-i18n";
	// 로어북 항목 하나: 접힌 줄(켜기·제목·키워드) + 펼치면 편집. 고치면 잠시 뒤 저절로 저장
	import { GripVertical, ChevronDown, ChevronRight, Copy, Trash2 } from "@lucide/svelte";
	import { Badge, Field, IconButton, Input, Switch, TagInput, Textarea } from "$shared/ui";
	import { CAST_CATEGORY, categoriesOf, entryTitle, isDraft, isValid, lorebook, type Entry } from "./lorebook.svelte";
	import { confirmAction } from "$shared/stores/confirm.svelte";
	import CastImages from "./CastImages.svelte";

	interface Props {
		entry: Entry;
		open?: boolean;
		ontoggle: () => void;
		/** 새 항목이 처음 저장돼 id가 바뀌었을 때 (펼친 상태를 이어가게) */
		onsaved?: (oldId: string, newId: string) => void;
		/** 여러 책을 섞어 보일 때 책 이름 */
		bookName?: string;
		/** 끌어서 순서 바꾸기 (Sortable.item) */
		drag?: Record<string, unknown>;
		/** 손잡이 (터치 화면에서 끌기) */
		grip?: Record<string, unknown>;
		dragging?: boolean;
		dragOver?: boolean;
	}
	let { entry, open = false, ontoggle, onsaved, bookName, drag, grip, dragging = false, dragOver = false }: Props = $props();

	// svelte-ignore state_referenced_locally
	let draft = $state<Entry>(structuredClone($state.snapshot(entry)));
	// svelte-ignore state_referenced_locally
	let saved = $state(JSON.stringify(entry));
	let saving = $state(false);
	let failed = $state(false);

	// 바깥(다른 화면)에서 같은 항목이 바뀌면 따라감
	$effect(() => {
		const s = JSON.stringify(entry);
		if (s !== saved && !saving) {
			draft = structuredClone($state.snapshot(entry));
			saved = s;
		}
	});

	const dirty = $derived(JSON.stringify(draft) !== saved);
	const valid = $derived(isValid(draft));

	$effect(() => {
		if (!dirty || !valid) return;
		const t = setTimeout(save, 600);
		return () => clearTimeout(t);
	});
	async function save() {
		if (saving || !isValid(draft)) return;
		saving = true;
		failed = false;
		const snapshot = $state.snapshot(draft) as Entry;
		try {
			const r = await lorebook.saveEntry(snapshot);
			saved = JSON.stringify(r);
			if (r.id !== snapshot.id) onsaved?.(snapshot.id, r.id);
			if (isDraft(snapshot) || JSON.stringify({ ...snapshot, id: r.id }) === saved) draft = structuredClone(r);
		} catch {
			failed = true;
		} finally {
			saving = false;
		}
	}
	async function remove() {
		// 쓴 내용이 있는 항목은 한 번 묻기
		if (!isDraft(draft) || draft.content.trim()) {
			const ok = await confirmAction({ title: $_("lorebook.entryDeleteTitle"), message: $_("lorebook.entryDeleteMsg", { values: { title: entryTitle(draft) } }), confirmLabel: $_("common.delete"), danger: true });
			if (!ok) return;
		}
		await lorebook.removeEntry(draft);
	}
	const status = $derived(saving ? $_("lorebook.statusSaving") : failed ? $_("lorebook.statusFailed") : !valid ? $_("lorebook.statusInvalid") : dirty ? $_("lorebook.statusEditing") : isDraft(draft) ? "" : $_("lorebook.statusSaved"));
</script>

<li class="entry" class:open class:off={!draft.enabled} class:draft={isDraft(draft)} class:dragging class:drag-over={dragOver} {...drag}>
	<div class="head">
		{#if grip && !open}<span class="grip" aria-hidden="true" {...grip}><GripVertical /></span>{/if}
		<Switch bind:checked={draft.enabled} label={$_("lorebook.entryEnableAria", { values: { title: entryTitle(draft) } })} hideLabel />
		<button class="toggle" aria-expanded={open} onclick={ontoggle}>
			{#if open}<ChevronDown />{:else}<ChevronRight />{/if}
			<span class="t">
				<b>{entryTitle(draft)}</b>
				{#if !open}
					<small>{draft.constant ? $_("lorebook.alwaysInsert") : draft.keys.length ? draft.keys.join(" · ") : $_("lorebook.noKeywords")}{bookName ? ` — ${bookName}` : ""}</small>
				{/if}
			</span>
		</button>
		{#if draft.category}<Badge>{draft.category}</Badge>{/if}
		{#if draft.constant}<Badge tone="accent">{$_("lorebook.constantBadge")}</Badge>{/if}
		<span class="prio" title={$_("lorebook.priorityTitle")}>{draft.priority}</span>
		{#if !open}<IconButton label={$_("lorebook.entryDeleteAria", { values: { title: entryTitle(draft) } })} size="sm" onclick={remove}><Trash2 /></IconButton>{/if}
	</div>
	{#if open}
		<div class="body">
			<!-- '캐릭터' 항목은 대사 이름이 비면 제목이 AI에게 가므로 "보내지 않음" 안내를 뺌 (5-F-2-6) -->
			<Field label={$_("lorebook.titleField")} hint={draft.category.trim() === CAST_CATEGORY ? undefined : $_("lorebook.titleHint")}>
				<Input bind:value={draft.comment} placeholder={draft.keys.join(", ") || $_("lorebook.titlePlaceholder")} />
			</Field>
			<Field label={$_("lorebook.catField")}>
				<Input bind:value={draft.category} placeholder={$_("lorebook.catPlaceholder")} list="wi-categories-{draft.id}" maxlength={30} />
				<datalist id="wi-categories-{draft.id}">
					{#each categoriesOf(lorebook.entries[draft.bookId] ?? []) as c (c)}<option value={c}></option>{/each}
				</datalist>
			</Field>
			<!-- 다인봇 등장인물 그림 (5-F-2-5): '캐릭터' 분류이고 저장된 항목일 때 -->
			{#if draft.category.trim() === CAST_CATEGORY}
				<!-- 다인봇 대사 이름 (5-F-2-6): AI에게 알리고 말머리에 쓰는 이름. 비우면 제목 → 첫 키워드 -->
				<Field label={$_("lorebook.castNameField")}>
					<Input bind:value={draft.castName} placeholder={draft.comment.trim() || draft.keys[0] || ""} maxlength={24} />
				</Field>
			{/if}
			{#if draft.category.trim() === CAST_CATEGORY && !isDraft(draft)}
				<Field label={$_("lorebook.castField")}>
					<CastImages entryId={draft.id} />
				</Field>
			{/if}
			<Field label={$_("lorebook.keysField")} hint={$_("lorebook.keysHint")}>
				<TagInput bind:value={draft.keys} placeholder={$_("lorebook.keysPlaceholder")} label={$_("lorebook.keysAddAria")} />
			</Field>
			<Field label={$_("lorebook.secKeysField")} hint={$_("lorebook.secKeysHint")}>
				<TagInput bind:value={draft.secondaryKeys} placeholder={$_("lorebook.secKeysPlaceholder")} label={$_("lorebook.secKeysAddAria")} />
			</Field>
			<Field label={$_("lorebook.contentField")} hint={$_("lorebook.contentHint")}>
				<Textarea bind:value={draft.content} rows={4} autosize maxRows={18} />
			</Field>
			<div class="opts">
				<Switch bind:checked={draft.constant} label={$_("lorebook.constantLabel")} description={$_("lorebook.constantDesc")} />
				<label class="prio-in">
					<span>{$_("lorebook.priorityTitle")}</span>
					<Input type="number" bind:value={draft.priority} aria-label={$_("lorebook.priorityTitle")} />
				</label>
			</div>
			<div class="foot">
				<span class="status" class:warn={!valid || failed}>{status}</span>
				<IconButton label={$_("lorebook.duplicateAria")} size="sm" disabled={isDraft(draft)} onclick={() => lorebook.duplicate(draft)}><Copy /></IconButton>
				<IconButton label={$_("common.delete")} size="sm" onclick={remove}><Trash2 /></IconButton>
			</div>
		</div>
	{/if}
</li>

<style>
	.entry {
		list-style: none;
		border: 1px solid var(--border);
		border-radius: var(--radius-md);
		background: var(--surface);
	}
	.entry:not(:first-child) {
		margin-top: var(--space-2);
	}
	.entry[draggable="true"]:not(.open) {
		cursor: grab;
	}
	/* 정규식 UI처럼 맨 왼쪽에 잡을 수 있는 드래그 핸들 항상 표시 */
	.grip {
		display: flex;
		align-items: center;
		padding: 4px 2px;
		color: var(--text-faint);
		cursor: grab;
		flex: none;
	}
	.grip:hover {
		color: var(--text-muted);
	}
	.grip:active {
		cursor: grabbing;
	}
	.grip :global(svg) {
		width: 16px;
		height: 16px;
	}
	@media (pointer: coarse) {
		.grip {
			padding: var(--space-2);
			margin: calc(var(--space-2) * -1) 0;
		}
	}
	.entry.dragging {
		opacity: 0.4;
	}
	.entry.drag-over {
		box-shadow: 0 -3px 0 var(--accent);
	}
	.entry.open {
		border-color: var(--border-strong);
	}
	.entry.draft {
		border-style: dashed;
	}
	.head {
		display: flex;
		align-items: center;
		gap: var(--space-2);
		padding: var(--space-2) var(--space-3);
	}
	.toggle {
		display: flex;
		align-items: center;
		gap: var(--space-2);
		flex: 1;
		min-width: 0;
		padding: 2px 0;
		border: none;
		background: transparent;
		text-align: left;
		color: inherit;
		font: inherit;
		cursor: pointer;
	}
	.toggle :global(svg) {
		flex: none;
		width: 15px;
		height: 15px;
		color: var(--text-muted);
	}
	.t {
		display: flex;
		flex-direction: column;
		min-width: 0;
		line-height: 1.35;
	}
	.t b {
		font-size: var(--text-sm);
		font-weight: 600;
		white-space: nowrap;
		overflow: hidden;
		text-overflow: ellipsis;
	}
	.t small {
		font-size: var(--text-xs);
		color: var(--text-muted);
		white-space: nowrap;
		overflow: hidden;
		text-overflow: ellipsis;
	}
	.off .t b {
		color: var(--text-faint);
	}
	.prio {
		flex: none;
		min-width: 28px;
		text-align: right;
		font-size: var(--text-xs);
		color: var(--text-faint);
		font-variant-numeric: tabular-nums;
	}
	.body {
		display: flex;
		flex-direction: column;
		gap: var(--space-3);
		padding: var(--space-2) var(--space-3) var(--space-3);
		border-top: 1px solid var(--border);
	}
	.opts {
		display: flex;
		flex-wrap: wrap;
		align-items: center;
		justify-content: space-between;
		gap: var(--space-3);
	}
	.prio-in {
		display: flex;
		align-items: center;
		gap: var(--space-2);
		font-size: var(--text-sm);
	}
	.prio-in :global(input) {
		width: 80px;
	}
	.foot {
		display: flex;
		align-items: center;
		gap: 2px;
	}
	.status {
		margin-right: auto;
		font-size: var(--text-xs);
		color: var(--text-faint);
	}
	.status.warn {
		color: var(--warning, #c98a1b);
	}
</style>
