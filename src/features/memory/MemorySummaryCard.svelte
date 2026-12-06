<script lang="ts">
	// 고급 기억 요약 (plans/memory-merge-plan.md P6): 오른쪽 패널 기억 탭 맨 위.
	// 요약된 원문은 프롬프트에서 빠지고 줄거리(롤업) + 최근 조각 요약이 대신 들어간다. 요금이 드는 실행은 버튼으로만 (미리보기 확인 뒤)
	import { onMount } from "svelte";
	import { _ } from "svelte-i18n";
	import type { SummaryChunk_Serialize, SummaryStatus_Serialize } from "$ipc/bindings";
	import { Badge, Button, Textarea } from "$shared/ui";
	import { call, commands } from "$shared/ipc/client";
	import { onEvent } from "$shared/ipc/events";
	import { toasts } from "$shared/stores/toast.svelte";
	import { confirmAction } from "$shared/stores/confirm.svelte";
	import type { Conversation } from "$features/character/library.svelte";

	let { conv, onopen, onchanged }: { conv: Conversation; onopen?: (conversationId: string, messageId: string) => void; onchanged?: () => void } = $props();

	const src = { source: "memory_graph" };
	let st = $state<SummaryStatus_Serialize | null>(null);
	let busy = $state(false);
	let progress = $state<{ chunks: number; messages: number } | null>(null);
	let rollup = $state("");

	/** 유효 조각 (처음부터 이어지는 non-stale) */
	const valid = $derived.by(() => {
		const out: SummaryChunk_Serialize[] = [];
		for (const c of st?.chunks ?? []) {
			if (c.stale) break;
			out.push(c);
		}
		return out;
	});
	const last = $derived(valid.at(-1) ?? null);

	async function load() {
		st = await call(commands.getMemorySummaryStatus(conv.id), { ...src, silent: true }).catch(() => null);
		rollup = last?.rollup ?? "";
	}
	onMount(() => {
		let off: (() => void) | undefined;
		void onEvent<{ conversationId: string; chunksSaved: number; messagesCovered: number }>("memory_summary::progress", (p) => {
			if (p.conversationId === conv.id) progress = { chunks: p.chunksSaved, messages: p.messagesCovered };
		}).then((u) => (off = u));
		return () => off?.();
	});
	$effect(() => {
		void conv.id;
		void load();
	});

	/** 미리보기로 메시지·조각·예상 토큰을 보여주고 확인을 받은 뒤 실행 */
	async function run(kind: "make" | "now") {
		const pv = await call(commands.previewMemorySummary(conv.id), src).catch(() => null);
		if (!pv) return;
		if (pv.messages === 0) {
			toasts.info($_("memoryStory.nothingToDo"));
			return;
		}
		const ok = await confirmAction({
			title: kind === "make" ? $_("memoryStory.makeTitle") : $_("memoryStory.nowTitle"),
			message: $_("memoryStory.previewMsg", { values: { messages: pv.messages, chunks: pv.chunks, tokens: pv.estTokens.toLocaleString() } }),
			confirmLabel: $_("memoryStory.runBtn"),
		});
		if (!ok) return;
		busy = true;
		progress = null;
		try {
			const r = await call(commands.runMemorySummary(conv.id), src);
			if (r.summaryMissing > 0) toasts.info($_("memoryStory.summaryMissing"));
			else toasts.success($_("memoryStory.done", { values: { chunks: r.chunksSaved, memories: r.memoriesCreated } }));
		} catch {
			/* 토스트는 call이 띄움 */
		} finally {
			busy = false;
			progress = null;
			await load();
			onchanged?.();
		}
	}

	async function remake() {
		if (!(await confirmAction({ title: $_("memoryStory.remakeTitle"), message: $_("memoryStory.remakeMsg"), confirmLabel: $_("memoryStory.remakeBtn") }))) return;
		await call(commands.resetMemorySummary(conv.id, null), src);
		await load();
		await run("make");
	}
	async function resummarizeFrom(c: SummaryChunk_Serialize) {
		await call(commands.resetMemorySummary(conv.id, c.id), src);
		await load();
		await run("now");
	}
	async function saveRollup() {
		if (!last || rollup.trim() === last.rollup.trim()) return;
		await call(commands.saveMemoryRollup(conv.id, rollup), src);
		await load();
	}
	async function undoRollup() {
		await call(commands.undoMemoryRollup(conv.id), src);
		await load();
	}
</script>

<section>
	<h4>{$_("memoryStory.heading")}</h4>
	{#if st}
		<p class="stat">
			{$_("memoryStory.status", { values: { done: st.summarized, total: st.total, next: st.untilNext, keep: st.keepRaw } })}
			{#if !st.auto}<Badge>{$_("memoryStory.autoOff")}</Badge>{/if}
		</p>
		{#if progress}<p class="stat">{$_("memoryStory.progress", { values: { chunks: progress.chunks, messages: progress.messages } })}</p>{/if}
		<div class="bar">
			{#if st.chunks.length === 0}
				<Button size="sm" loading={busy} onclick={() => run("make")}>{$_("memoryStory.makeBtn")}</Button>
			{:else}
				<Button size="sm" loading={busy} disabled={st.pending === 0} onclick={() => run("now")}>{$_("memoryStory.nowBtn")}</Button>
				<Button size="sm" variant="ghost" disabled={busy} onclick={remake}>{$_("memoryStory.remakeBtn")}</Button>
			{/if}
		</div>

		{#if last}
			<label class="lbl" for="mem-rollup-{conv.id}">{$_("memoryStory.rollupLabel")}</label>
			<Textarea id="mem-rollup-{conv.id}" bind:value={rollup} autosize rows={3} maxRows={12} placeholder={$_("memoryStory.rollupPlaceholder")} onblur={saveRollup} />
			{#if last.prevRollup != null}
				<div class="bar"><Button size="sm" variant="ghost" onclick={undoRollup}>{$_("memoryStory.undoBtn")}</Button></div>
			{/if}
		{/if}

		{#if st.chunks.length}
			<details>
				<summary>{$_("memoryStory.chunks", { values: { count: st.chunks.length } })}</summary>
				<ol class="chunks">
					{#each st.chunks as c (c.id)}
						<li class:stale={c.stale}>
							<div class="row">
								{#if onopen && c.msgIds[0]}
									<button type="button" class="range" onclick={() => onopen(conv.id, c.msgIds[0])}>#{c.fromSeq}–{c.toSeq}</button>
								{:else}
									<span class="range">#{c.fromSeq}–{c.toSeq}</span>
								{/if}
								{#if c.stale}<Badge tone="warning">{$_("memoryStory.stale")}</Badge>{/if}
								<span class="grow"></span>
								{#if c.stale || c.id === st.staleFrom}
									<Button size="sm" variant="ghost" disabled={busy} onclick={() => resummarizeFrom(c)}>{$_("memoryStory.resummarize")}</Button>
								{/if}
							</div>
							<p>{c.text}</p>
						</li>
					{/each}
				</ol>
			</details>
		{/if}
	{/if}
</section>

<style>
	.bar {
		display: flex;
		align-items: center;
		flex-wrap: wrap;
		gap: var(--space-2);
		margin: var(--space-2) 0;
	}
	.grow {
		flex: 1;
	}
	.stat {
		font-size: var(--text-xs);
		color: var(--text-muted);
		display: flex;
		gap: var(--space-2);
		align-items: center;
		flex-wrap: wrap;
	}
	.lbl {
		display: block;
		font-size: var(--text-sm);
		margin-top: var(--space-2);
		margin-bottom: var(--space-1);
	}
	.chunks {
		list-style: none;
		padding: 0;
		margin: var(--space-2) 0 0;
		display: flex;
		flex-direction: column;
		gap: var(--space-2);
	}
	.chunks li {
		border-left: 2px solid var(--border);
		padding-left: var(--space-2);
	}
	.chunks li.stale {
		opacity: 0.7;
		border-left-color: var(--warning);
	}
	.chunks p {
		margin: var(--space-1) 0 0;
		font-size: var(--text-sm);
		overflow-wrap: anywhere;
	}
	.row {
		display: flex;
		align-items: center;
		gap: var(--space-2);
	}
	.range {
		font-size: var(--text-xs);
		color: var(--text-muted);
		background: none;
		border: none;
		padding: 0;
		cursor: pointer;
		font-variant-numeric: tabular-nums;
	}
	span.range {
		cursor: default;
	}
	details summary {
		cursor: pointer;
		font-size: var(--text-sm);
		color: var(--text-muted);
	}
</style>
