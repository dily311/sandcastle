<script lang="ts">
	// 로어북 항목 → 대화방 폰 커스텀 연락처로 복사 (다인봇 카드의 등장인물 등).
	// 복사본이라 로어북을 고쳐도 연락처는 그대로이고, 연락처를 고쳐도 로어북은 그대로
	import { _ } from "svelte-i18n";
	import { onMount } from "svelte";
	import type { WorldInfoEntry } from "$ipc/bindings";
	import { Button, Dialog, Switch } from "$shared/ui";
	import { call, commands } from "$shared/ipc/client";
	import { toasts } from "$shared/stores/toast.svelte";
	import { library, type Conversation } from "$features/character/library.svelte";
	import { chatPhone, entryName, hostedOwner, isPersonEntry } from "./chatPhone.svelte";

	let { conv, onclose }: { conv: Conversation; onclose: () => void } = $props();

	let open = $state(true);
	let loading = $state(true);
	let entries = $state<WorldInfoEntry[]>([]);
	let all = $state(false);
	let picked = $state<Record<string, boolean>>({});
	let saving = $state(false);

	/** 이 대화방이 쓰는 로어북: 대화방에 건 것 + 캐릭터에 딸린 것 */
	const bookIds = $derived([...new Set([...conv.worldInfoIds, ...(library.character(conv.characterId)?.worldInfoIds ?? [])])]);
	onMount(async () => {
		try {
			const lists = await Promise.all(bookIds.map((id) => call(commands.getWorldinfoEntries(id), { source: "phone", silent: true }).catch(() => [] as WorldInfoEntry[])));
			entries = lists.flat().filter((e) => entryName(e));
		} finally {
			loading = false;
		}
	});
	const existing = $derived(new Set(chatPhone.custom.map((c) => c.name.trim())));
	const shown = $derived(entries.filter((e) => all || isPersonEntry(e)));
	const chosen = $derived(shown.filter((e) => picked[e.id]));

	async function save() {
		const persona = hostedOwner(conv)?.id ?? library.convPersonaId(conv);
		saving = true;
		try {
			for (const e of chosen) await chatPhone.importEntry(conv.id, persona, e);
			toasts.success($_("chatPhone.imported", { values: { n: chosen.length } }));
			open = false;
			onclose();
		} finally {
			saving = false;
		}
	}
</script>

<Dialog bind:open title={$_("chatPhone.fromLorebook")} description={$_("chatPhone.importDesc")} {onclose}>
	{#if loading}
		<p class="none">{$_("phoneExtra.loading")}</p>
	{:else if !bookIds.length}
		<p class="none">{$_("chatPhone.noBooks")}</p>
	{:else}
		<div class="all"><Switch bind:checked={all} label={$_("chatPhone.showAllEntries")} /></div>
		{#if !shown.length}
			<p class="none">{$_("chatPhone.noEntries")}</p>
		{:else}
			<ul>
				{#each shown as e (e.id)}
					{@const name = entryName(e)}
					<li>
						<label>
							<input type="checkbox" bind:checked={picked[e.id]} />
							<b>{name}</b>
							{#if existing.has(name)}<span class="dup">{$_("chatPhone.alreadyAdded")}</span>{/if}
							<span class="desc">{e.content.slice(0, 120)}</span>
						</label>
					</li>
				{/each}
			</ul>
		{/if}
	{/if}
	{#snippet footer()}
		<Button variant="ghost" onclick={() => ((open = false), onclose())}>{$_("common.cancel")}</Button>
		<Button variant="primary" disabled={!chosen.length || saving} onclick={save}>{$_("chatPhone.importBtn", { values: { n: chosen.length } })}</Button>
	{/snippet}
</Dialog>

<style>
	.all {
		display: flex;
		align-items: center;
		gap: var(--space-2);
		margin-bottom: var(--space-2);
	}
	ul {
		display: flex;
		flex-direction: column;
		gap: var(--space-1);
		max-height: 50vh;
		margin: 0;
		padding: 0;
		list-style: none;
		overflow: auto;
	}
	li label {
		display: grid;
		grid-template-columns: auto 1fr auto;
		gap: 0 var(--space-2);
		align-items: center;
		padding: var(--space-2);
		border-radius: var(--radius-sm);
		cursor: pointer;
	}
	li label:hover {
		background: var(--surface-hover);
	}
	.desc {
		grid-column: 2 / 4;
		overflow: hidden;
		color: var(--text-muted);
		font-size: var(--text-sm);
		text-overflow: ellipsis;
		white-space: nowrap;
	}
	.dup {
		color: var(--text-faint);
		font-size: var(--text-xs);
	}
	.none {
		color: var(--text-muted);
	}
</style>
