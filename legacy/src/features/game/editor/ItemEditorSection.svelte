<script lang="ts">
	// 소지품 편집 (4-A-2): 이름·설명·분류·최대 수량·하나만·핵심·소모성과 "AI가 줄 수 있음".
	// AI 지급은 여기서 켠 아이템만, 한 응답에 하나 (game/state_prompt.rs·runtime::plan_ai_items).
	import { _ } from "svelte-i18n";
	import { Plus, Search, X } from "@lucide/svelte";
	import type { GameItemsInput } from "$features/game/types";
	import { Field, IconButton, Input, Switch, Textarea } from "$shared/ui";
	import { confirmAction } from "$shared/stores/confirm.svelte";

	let { items = $bindable([]), gameId }: { items: GameItemsInput[]; gameId: string } = $props();

	let selected = $state<number | null>(items.length ? 0 : null);
	let query = $state("");
	const rows = $derived(items.map((item, index) => ({ item, index })).filter(({ item }) => `${item.name} ${item.kind ?? ""}`.toLowerCase().includes(query.trim().toLowerCase())));
	const active = $derived(selected !== null ? items[selected] : undefined);

	const settings = (it: GameItemsInput) => (it.settingsJson && typeof it.settingsJson === "object" ? (it.settingsJson as Record<string, unknown>) : {});
	const aiGivable = (it: GameItemsInput) => settings(it).aiGivable === true;
	function setAiGivable(it: GameItemsInput, on: boolean) {
		it.settingsJson = { ...settings(it), aiGivable: on };
	}

	function add() {
		items.push({
			id: crypto.randomUUID(),
			gameId,
			name: $_("gameEditor.newItemName"),
			description: "",
			icon: null,
			kind: null,
			maxStack: 99,
			isUnique: false,
			isKey: false,
			consumable: false,
			useEffect: null,
			useCondition: null,
			onAcquireEventId: null,
			settingsJson: {},
		});
		selected = items.length - 1;
	}

	async function remove(index: number) {
		const ok = await confirmAction({ title: $_("common.delete"), message: $_("gameEditor.deleteItemConfirm", { values: { name: items[index].name } }), confirmLabel: $_("common.delete"), danger: true });
		if (!ok) return;
		items.splice(index, 1);
		selected = items.length ? Math.max(0, index - 1) : null;
	}
</script>

<div class="sub-editor-layout">
	<div class="item-list-pane">
		<div class="pane-header">
			<Input bind:value={query} placeholder={$_("gameEditor.searchItems")} aria-label={$_("gameEditor.searchItems")}>
				{#snippet leading()}<Search />{/snippet}
			</Input>
			<IconButton label={$_("gameEditor.addItemAria")} size="md" onclick={add}><Plus /></IconButton>
		</div>
		<div class="scroll-list">
			{#each rows as row (row.item.id)}
				<!-- svelte-ignore a11y_click_events_have_key_events -->
				<!-- svelte-ignore a11y_no_static_element_interactions -->
				<div class="list-item" class:active={selected === row.index} onclick={() => (selected = row.index)}>
					<div class="item-info">
						<span class="title">{row.item.name}</span>
						{#if row.item.kind}<span class="type">{row.item.kind}</span>{/if}
					</div>
					<IconButton class="icon-del" size="sm" label={$_("gameEditor.deleteItemAria")} onclick={() => remove(row.index)}><X /></IconButton>
				</div>
			{:else}
				<div class="empty-text">{$_("gameEditor.noItems")}</div>
			{/each}
		</div>
	</div>

	<div class="item-detail-pane">
		{#if active}
			<div class="form">
				<Field label={$_("gameEditor.itemNameLabel")} required><Input bind:value={active.name} /></Field>
				<Field label={$_("gameEditor.sceneDescLabel")}><Textarea value={active.description ?? ""} oninput={(e) => (active.description = e.currentTarget.value)} rows={3} autosize maxRows={8} /></Field>
				<Field label={$_("gameEditor.itemKindLabel")}><Input value={active.kind ?? ""} oninput={(e) => (active.kind = e.currentTarget.value.trim() || null)} /></Field>
				<Field label={$_("gameEditor.itemMaxStackLabel")}><Input type="number" value={String(active.maxStack)} onchange={(e) => (active.maxStack = Math.max(1, Math.floor(Number(e.currentTarget.value) || 1)))} /></Field>
				<Switch checked={active.isUnique} label={$_("gameEditor.itemUniqueLabel")} onchange={(v) => (active.isUnique = v)} />
				<Switch checked={active.isKey} label={$_("gameEditor.itemKeyLabel")} onchange={(v) => (active.isKey = v)} />
				<Switch checked={active.consumable} label={$_("gameEditor.itemConsumableLabel")} onchange={(v) => (active.consumable = v)} />
				<Switch checked={aiGivable(active)} label={$_("gameEditor.itemAiGivableLabel")} description={$_("gameEditor.itemAiGivableDesc")} onchange={(v) => setAiGivable(active, v)} />
			</div>
		{:else}
			<div class="no-selection">{$_("gameEditor.selectOrAddItem")}</div>
		{/if}
	</div>
</div>

<style>
	.sub-editor-layout {
		display: grid;
		grid-template-columns: 320px 1fr;
		height: 100%;
		min-height: 500px;
	}
	.item-list-pane,
	.item-detail-pane {
		display: flex;
		flex-direction: column;
		overflow: hidden;
	}
	.scroll-list {
		flex: 1;
		overflow-y: auto;
		padding: var(--space-2);
		display: flex;
		flex-direction: column;
		gap: var(--space-1);
	}
	.list-item {
		display: flex;
		justify-content: space-between;
		align-items: center;
		padding: var(--space-2) var(--space-3);
		background: var(--surface);
		border-radius: var(--radius-md);
		cursor: pointer;
		border: 1px solid transparent;
	}
	.list-item:hover {
		border-color: var(--border-strong);
	}
	.list-item.active {
		border-color: var(--accent);
		background: var(--accent-soft);
	}
	.item-info {
		display: flex;
		flex-direction: column;
		min-width: 0;
	}
	.type {
		font-size: var(--text-xs);
		color: var(--text-muted);
	}
	.empty-text,
	.no-selection {
		color: var(--text-faint);
		text-align: center;
		padding: var(--space-6);
	}
	.item-detail-pane {
		padding: var(--space-5);
		overflow-y: auto;
	}
	.form {
		display: flex;
		flex-direction: column;
		gap: var(--space-3);
		max-width: var(--page-reading);
	}
</style>
