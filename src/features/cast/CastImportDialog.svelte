<script lang="ts">
	// 로어북 → 출연진 가져오기 (M46): 캐릭터(또는 대화방)의 로어북 항목을 여러 개 골라 출연진으로.
	// '캐릭터' 분류의 켜진 항목을 미리 고르고, 원본은 그대로 두기·끄기·지우기 중에서 고른다 (그대로 두면 설명이 두 번 들어갈 수 있음)
	import { _ } from "svelte-i18n";
	import { Badge, Button, Dialog, Segmented } from "$shared/ui";
	import type { CastCandidate, CastSourceAction } from "$ipc/bindings";
	import { call, commands } from "$shared/ipc/client";
	import { toasts } from "$shared/stores/toast.svelte";
	import { castStore } from "$features/character/castStore.svelte";
	import { CAST_CATEGORY, lorebook } from "$features/lorebook/lorebook.svelte";

	interface Props {
		open: boolean;
		owner: { characterId?: string; conversationId?: string };
		/** 가져온 뒤 */
		ondone: () => void;
	}
	let { open = $bindable(), owner, ondone }: Props = $props();
	const src = { source: "cast" };

	let candidates = $state<CastCandidate[]>([]);
	let picked = $state<Set<string>>(new Set());
	let action = $state<CastSourceAction>("disable");
	let busy = $state(false);
	let loaded = $state(false);

	$effect(() => {
		if (!open) return;
		loaded = false;
		void call(commands.listCastCandidates(owner.characterId ?? null, owner.conversationId ?? null), { ...src, silent: true })
			.catch(() => [] as CastCandidate[])
			.then((list) => {
				candidates = list;
				picked = new Set(list.filter((c) => c.enabled && c.category.trim() === CAST_CATEGORY && c.name).map((c) => c.id));
				loaded = true;
			});
	});

	const books = $derived.by(() => {
		const out: { id: string; name: string; items: CastCandidate[] }[] = [];
		for (const c of candidates) {
			let b = out.find((x) => x.id === c.bookId);
			if (!b) out.push((b = { id: c.bookId, name: c.bookName, items: [] }));
			b.items.push(c);
		}
		return out;
	});

	function toggle(id: string, on: boolean) {
		const next = new Set(picked);
		if (on) next.add(id);
		else next.delete(id);
		picked = next;
	}
	async function run() {
		if (!picked.size || busy) return;
		busy = true;
		try {
			const ids = candidates.filter((c) => picked.has(c.id)).map((c) => c.id);
			const added = await call(commands.importCastFromLorebook(owner.characterId ?? null, owner.conversationId ?? null, ids, action), src);
			toasts.success($_("cast.importDone", { values: { count: String(added.length) } }));
			castStore.forget();
			// 원본을 끄거나 지웠으면 로어북 화면도 다시 읽게
			if (action !== "keep") for (const b of new Set(candidates.filter((c) => picked.has(c.id)).map((c) => c.bookId))) void lorebook.loadEntries(b, true);
			open = false;
			ondone();
		} finally {
			busy = false;
		}
	}
</script>

<Dialog bind:open title={$_("cast.importTitle")} description={$_("cast.importDesc")} size="lg">
	{#if loaded && !candidates.length}
		<p class="empty">{$_("cast.importEmpty")}</p>
	{:else}
		<div class="books">
			{#each books as b (b.id)}
				<section>
					<h4>{b.name}</h4>
					<ul>
						{#each b.items as c (c.id)}
							<li class:off={!c.enabled}>
								<label>
									<input type="checkbox" checked={picked.has(c.id)} disabled={!c.name} onchange={(e) => toggle(c.id, e.currentTarget.checked)} />
									<span class="t">
										<b>{c.name || $_("cast.unnamed")}</b>
										<small>{c.content.slice(0, 80)}</small>
									</span>
								</label>
								{#if c.category}<Badge>{c.category}</Badge>{/if}
								{#if c.constant}<Badge tone="accent">{$_("cast.alwaysBadge")}</Badge>{/if}
							</li>
						{/each}
					</ul>
				</section>
			{/each}
		</div>
		<div class="action">
			<Segmented
				label={$_("cast.importSourceLabel")}
				bind:value={action}
				options={[
					{ value: "disable", label: $_("cast.importDisable") },
					{ value: "delete", label: $_("cast.importDelete") },
					{ value: "keep", label: $_("cast.importKeep") },
				]}
			/>
			<p class="hint">{$_(action === "keep" ? "cast.importKeepHint" : action === "delete" ? "cast.importDeleteHint" : "cast.importDisableHint")}</p>
		</div>
	{/if}
	{#snippet footer()}
		<Button variant="ghost" onclick={() => (open = false)}>{$_("common.cancel")}</Button>
		<Button variant="primary" loading={busy} disabled={!picked.size} onclick={run}>{$_("cast.importRun", { values: { count: String(picked.size) } })}</Button>
	{/snippet}
</Dialog>

<style>
	.books {
		display: flex;
		flex-direction: column;
		gap: var(--space-3);
		max-height: 50vh;
		padding: var(--space-1);
		overflow: auto;
	}
	h4 {
		margin: 0 0 var(--space-1);
		font-size: var(--text-sm);
		color: var(--text-muted);
	}
	ul {
		margin: 0;
		padding: 0;
		list-style: none;
	}
	li {
		display: flex;
		align-items: center;
		gap: var(--space-2);
		padding: var(--space-1) 0;
	}
	li.off .t b {
		color: var(--text-faint);
	}
	label {
		display: flex;
		align-items: center;
		gap: var(--space-2);
		flex: 1;
		min-width: 0;
		cursor: pointer;
	}
	.t {
		display: flex;
		flex-direction: column;
		min-width: 0;
	}
	.t b {
		font-size: var(--text-sm);
	}
	.t small {
		font-size: var(--text-xs);
		color: var(--text-muted);
		white-space: nowrap;
		overflow: hidden;
		text-overflow: ellipsis;
	}
	.action {
		display: flex;
		flex-direction: column;
		gap: var(--space-1);
		margin-top: var(--space-3);
	}
	.hint,
	.empty {
		margin: 0;
		font-size: var(--text-xs);
		color: var(--text-muted);
	}
</style>
