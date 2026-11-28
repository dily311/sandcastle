<script lang="ts">
	import { onMount } from "svelte";
	import { _ } from "svelte-i18n";
	import { ArrowLeft, Link2, Trash2 } from "@lucide/svelte";
	import type { DataOverview_Serialize as Overview } from "$ipc/bindings";
	import { Badge, Button, IconButton, Select, Spinner, ShowMore, Pager } from "$shared/ui";
	import { nav } from "$app/nav.svelte";
	import { call, commands } from "$shared/ipc/client";
	import { confirmAction } from "$shared/stores/confirm.svelte";
	import { jobs } from "$shared/stores/jobs.svelte";
	import { toasts } from "$shared/stores/toast.svelte";
	import { relative } from "$shared/time";
	import { library } from "$features/character/library.svelte";
	import Section from "./Section.svelte";
	import Group from "./Group.svelte";

	const src = { source: "data" };
	let data = $state<Overview | null>(null);
	let orphanPicked = $state<Set<string>>(new Set());
	let orphanTargetChar = $state("");

	onMount(load);
	async function load() {
		data = await call(commands.getDataOverview(), src).catch(() => null);
		orphanPicked = new Set();
		if (!orphanTargetChar && data?.characters.length) orphanTargetChar = data.characters[0].id;
	}

	const charOptions = $derived((data?.characters ?? []).map((c) => ({ value: c.id, label: c.name })));
	const convTitle = (c: { title: string | null; mode: string | null }) => c.title || (c.mode === "phone" ? $_("settings.dataSec.phoneChat") : $_("settings.dataSec.untitled"));

	function pickOrphan(id: string, on: boolean) {
		const next = new Set(orphanPicked);
		if (on) next.add(id);
		else next.delete(id);
		orphanPicked = next;
	}
	function toggleAllOrphans() {
		if (!data) return;
		if (orphanPicked.size === data.orphanConversations.length) orphanPicked = new Set();
		else orphanPicked = new Set(data.orphanConversations.map((c) => c.id));
	}
	async function reassignOrphans(ids: string[]) {
		if (!ids.length || !orphanTargetChar) return;
		const charName = data?.characters.find((c) => c.id === orphanTargetChar)?.name ?? $_("settings.dataSec.counts.characters");
		const n = await call(commands.reassignConversationsCharacter(ids, orphanTargetChar), src);
		toasts.success($_("settings.dataSec.orphanReassigned", { values: { count: n, name: charName } }));
		await Promise.all([load(), library.load()]);
	}
	async function removeOrphans(ids: string[]) {
		if (!ids.length) return;
		if (!(await confirmAction({ title: $_("settings.dataSec.orphanDeleteTitle"), message: $_("settings.dataSec.orphanDeleteMsg", { values: { count: ids.length } }), confirmLabel: $_("settings.dataSec.deleteCountBtn", { values: { count: ids.length } }), danger: true }))) return;
		const removed = await jobs.run($_("settings.dataSec.orphanDeleteJob", { values: { count: ids.length } }), () => call(commands.deleteConversations(ids), src), { group: $_("settings.dataSec.deleteConvGroup") });
		if (removed !== undefined) toasts.success($_("settings.dataSec.orphanDeleteDone", { values: { count: removed } }));
		await Promise.all([load(), library.load()]);
	}
	// 나눠 그리기 (1-K-4, Q7): 처음 몇 개만 그리고 끝에서 더. 거르기·찾기가 바뀌면 처음부터
	const orphanPager = new Pager();
</script>

<Section title={$_("settings.dataSec.orphanGroup")} lead={$_("settings.dataSec.orphanDesc")}>
	{#snippet actions()}
		<Button size="sm" variant="ghost" onclick={() => nav.go({ page: "settings", tab: "data" })}>{#snippet icon()}<ArrowLeft />{/snippet}{$_("common.back")}</Button>
	{/snippet}
	{#if !data}
		<div class="loading"><Spinner /></div>
	{:else}
		<Group title={$_("settings.dataSec.orphanGroup")}>
			{#snippet aside()}
				{#if data?.orphanConversations.length}
					<div class="orphan-bar">
						<Button size="sm" variant="ghost" onclick={toggleAllOrphans}>
							{orphanPicked.size === data.orphanConversations.length ? $_("settings.dataSec.deselectAll") : $_("settings.dataSec.selectAll")}
						</Button>
						{#if orphanPicked.size && charOptions.length}
							<Select bind:value={orphanTargetChar} options={charOptions} aria-label={$_("settings.dataSec.targetChar")} />
							<Button size="sm" variant="secondary" onclick={() => reassignOrphans([...orphanPicked])}>{#snippet icon()}<Link2 />{/snippet}{$_("settings.dataSec.linkCount", { values: { count: orphanPicked.size } })}</Button>
						{/if}
						{#if orphanPicked.size}
							<Button size="sm" variant="danger" onclick={() => removeOrphans([...orphanPicked])}>{#snippet icon()}<Trash2 />{/snippet}{$_("settings.dataSec.deleteCount", { values: { count: orphanPicked.size } })}</Button>
						{/if}
					</div>
				{/if}
			{/snippet}
			{#if data.orphanConversations.length}
				<ul class="orphan-list">
					{#each orphanPager.take(data.orphanConversations) as v (v.id)}
						<li class="orphan-row">
							<label>
								<input type="checkbox" checked={orphanPicked.has(v.id)} onchange={(e) => pickOrphan(v.id, e.currentTarget.checked)} />
								<span class="t">{convTitle(v)}</span>
								{#if v.mode === "phone"}<Badge>{$_("settings.dataSec.phoneBadge")}</Badge>{/if}
								<span class="meta">{$_("settings.dataSec.msgCount", { values: { count: v.messageCount } })}</span>
								<span class="when">{v.lastMessageAt ? relative(v.lastMessageAt) : ""}</span>
							</label>
							<div class="orphan-acts">
								{#if charOptions.length}
									<Button size="sm" variant="ghost" title={$_("settings.dataSec.linkToCharTitle")} onclick={() => reassignOrphans([v.id])}>{#snippet icon()}<Link2 />{/snippet}{$_("settings.dataSec.linkBtn")}</Button>
								{/if}
								<IconButton size="sm" variant="danger" label={$_("common.delete")} onclick={() => removeOrphans([v.id])}><Trash2 /></IconButton>
							</div>
						</li>
					{/each}
				</ul>
				<ShowMore pager={orphanPager} total={data.orphanConversations.length} />
			{:else}
				<p class="orphan-empty">{$_("settings.dataSec.orphanEmpty")}</p>
			{/if}
		</Group>
	{/if}
</Section>

<style>
	.loading {
		display: grid;
		place-items: center;
		padding: var(--space-8);
	}
	.orphan-bar {
		display: flex;
		align-items: center;
		gap: var(--space-2);
		flex-wrap: wrap;
	}
	.orphan-list {
		list-style: none;
		margin: 0;
		padding: 0;
	}
	.orphan-row {
		display: flex;
		align-items: center;
		justify-content: space-between;
		gap: var(--space-3);
		padding: var(--space-2) 0;
		border-bottom: 1px solid var(--border);
	}
	.orphan-row:last-child {
		border-bottom: none;
	}
	.orphan-row label {
		display: flex;
		align-items: center;
		gap: var(--space-2);
		flex: 1;
		min-width: 0;
		cursor: pointer;
	}
	.t {
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
		font-size: var(--text-sm);
	}
	.meta,
	.when {
		font-size: var(--text-xs);
		color: var(--text-faint);
		white-space: nowrap;
	}
	.orphan-acts {
		display: flex;
		align-items: center;
		gap: var(--space-1);
		flex: none;
	}
	.orphan-empty {
		margin: 0;
		padding: var(--space-4) 0;
		color: var(--text-muted);
		font-size: var(--text-sm);
	}
</style>
