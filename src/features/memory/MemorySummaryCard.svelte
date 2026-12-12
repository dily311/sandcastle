<script lang="ts">
	// 고급 기억 머리줄 (plans/memory-merge-plan.md P6): 오른쪽 패널 기억 탭 맨 위.
	// 버튼 하나("기억 만들기" / "지금 정리")가 조각 요약과 기억 추출을 한 번에 한다. 요금이 드는 실행은 미리보기 확인 뒤에만.
	// 줄거리(롤업)는 펼쳐 두고(접을 수 있음), 조각 목록·처음부터 다시는 ⋯ 메뉴로. 자동 요약이 실패하면 그 이유를 보인다 (M84).
	import { onMount } from "svelte";
	import { _ } from "svelte-i18n";
	import { Check, Columns3, Ellipsis, Languages, Network, Pencil, Plus, RotateCcw, Sparkles } from "@lucide/svelte";
	import type { SummaryChunk_Serialize, SummaryStatus_Serialize } from "$ipc/bindings";
	import { Badge, Button, ContextMenu, IconButton, Textarea, type MenuItem } from "$shared/ui";
	import { call, commands } from "$shared/ipc/client";
	import { onEvent } from "$shared/ipc/events";
	import { toasts } from "$shared/stores/toast.svelte";
	import { confirmAction } from "$shared/stores/confirm.svelte";
	import type { Conversation } from "$features/character/library.svelte";
	import { RunningTask } from "./runningTask.svelte";
	import RelationBoard from "./RelationBoard.svelte";
	import { plugins } from "$shared/stores/plugins.svelte";
	import { memoryTranslate } from "./memoryTranslate.svelte";

	let {
		conv,
		onopen,
		onchanged,
		onaddnote,
		onopenboard,
	}: {
		conv: Conversation;
		onopen?: (conversationId: string, messageId: string) => void;
		onchanged?: () => void;
		/** 단기기억 메모 추가 (단기기억이 켜졌을 때만, 맨 위 버튼 묶음에) */
		onaddnote?: () => void;
		/** 기억 보드 열기 (M95) */
		onopenboard?: () => void;
	} = $props();

	const src = { source: "memory_graph" };
	let st = $state<SummaryStatus_Serialize | null>(null);
	let busy = $state(false);
	let progress = $state<{ chunks: number; messages: number } | null>(null);
	let rollup = $state("");
	let rollupBefore = "";
	/** 줄거리 고치는 중 (연필을 눌러야 입력칸) */
	let editing = $state(false);
	let menu = $state<{ x: number; y: number; align?: "start" | "end" } | null>(null);
	/** 관계도 스냅샷 창 (M60) — 연 조각 id */
	let relOpen = $state(false);
	let relStart = $state<string | null>(null);
	const hasRelations = $derived(!!st?.chunks.some((c) => c.relations?.length));
	const summaryChunks = $derived((st?.chunks ?? []).filter((c) => !c.id.startsWith("relations-only:")));
	// ---- 번역해서 보기 (M65): 줄거리·조각 글을 내 언어로. 번역 기능이 켜졌을 때만, 누를 때만 요금 (이미 번역한 문장은 캐시에서) ----
	//   (메모리 탭 공용 스위치 — 장기기억·단기기억 카드와 함께. 번역은 뒤에서 끝까지, 스위치는 보기만 바꿈)
	const shownText = (t: string) => memoryTranslate.text(t);
	onMount(() => memoryTranslate.register(() => [last ? last.rollup.trim() || last.text : "", ...summaryChunks.map((c) => c.text)]));
	$effect(() => {
		void st;
		memoryTranslate.refresh();
	});
	function openRelations(id: string | null) {
		relStart = id;
		relOpen = true;
	}
	/** 관계도 보기: 없으면 마지막 조각으로 만들지 물어보고 만든다 (M95, 누를 때만 요금) */
	let makingRelations = $state(false);
	async function relationsButton() {
		if (hasRelations) return openRelations(null);
		const lastChunk = valid.at(-1);
		if (makingRelations || (!lastChunk && !st?.total)) return;
		const ok = await confirmAction({
			title: $_("memoryStory.relationsMakeTitle"),
			message: lastChunk
				? $_("memoryStory.relationsMakeMsg", { values: { from: lastChunk.fromSeq, to: lastChunk.toSeq } })
				: $_("memoryStory.relationsMakeNoSummaryMsg"),
			confirmLabel: $_("memoryStory.relationsMakeBtn"),
		});
		if (!ok) return;
		makingRelations = true;
		try {
			await call(commands.generateMemoryRelations(conv.id), src);
			await load();
			if (st?.chunks.some((c) => c.relations?.length)) openRelations(null);
			else toasts.info($_("memoryStory.relationsMakeEmpty"));
		} finally {
			makingRelations = false;
		}
	}

	/** 유효 조각 (처음부터 이어지는 non-stale) */
	const valid = $derived.by(() => {
		const out: SummaryChunk_Serialize[] = [];
		for (const c of summaryChunks) {
			if (c.stale) break;
			out.push(c);
		}
		return out;
	});
	const last = $derived(valid.at(-1) ?? null);
	const staleCount = $derived(summaryChunks.filter((c) => c.stale).length);
	const firstStale = $derived(summaryChunks.find((c) => c.stale) ?? null);

	async function load() {
		st = await call(commands.getMemorySummaryStatus(conv.id), { ...src, silent: true }).catch(() => null);
		// 줄거리를 아직 따로 안 만들었으면 마지막 조각 글이 줄거리다 (미리보기와 같게)
		rollupBefore = last ? last.rollup.trim() || last.text : "";
		rollup = rollupBefore;
	}
	// 탭을 바꿨다 돌아오거나 자동 실행이어도 진행 중인지 보이게 (끝나면 다시 읽고 기억 목록도 새로)
	const task = new RunningTask("memory_graph", () => conv.id, () => {
		progress = null;
		void load();
		onchanged?.();
	});
	const running = $derived(busy || task.running);
	onMount(() => {
		let off: (() => void) | undefined;
		void onEvent<{ conversationId: string; chunksSaved: number; messagesCovered: number }>("memory_summary::progress", (p) => {
			if (p.conversationId !== conv.id) return;
			progress = { chunks: p.chunksSaved, messages: p.messagesCovered };
			// 조각마다 저장되므로 그때그때 기억 목록·줄거리를 새로 (중간에 끊겨도 저장된 것은 다 보이게)
			void load();
			onchanged?.();
		}).then((u) => (off = u));
		return () => {
			off?.();
			task.close();
		};
	});
	$effect(() => {
		void conv.id;
		progress = null;
		void load();
		void task.check();
	});

	/** 미리보기로 메시지·조각·예상 토큰을 보여주고 확인을 받은 뒤 실행 */
	async function run() {
		const pv = await call(commands.previewMemorySummary(conv.id), src).catch(() => null);
		if (!pv) return;
		if (pv.messages === 0) {
			toasts.info($_("memoryStory.nothingToDo"));
			return;
		}
		const first = !summaryChunks.length;
		const ok = await confirmAction({
			title: first ? $_("memoryStory.makeTitle") : $_("memoryStory.nowTitle"),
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
		await run();
	}
	async function resummarizeFrom(c: SummaryChunk_Serialize) {
		await call(commands.resetMemorySummary(conv.id, c.id), src);
		await load();
		await run();
	}
	async function saveRollup() {
		editing = false;
		if (!last || rollup.trim() === rollupBefore.trim()) return;
		await call(commands.saveMemoryRollup(conv.id, rollup), src);
		await load();
	}
	// ---- 조각 하나 고치기·다시 정리 (M85) ----
	let chunkEdit = $state<{ id: string; text: string } | null>(null);
	let chunkBusy = $state<string | null>(null);
	async function saveChunk() {
		const e = chunkEdit;
		chunkEdit = null;
		if (!e) return;
		const before = st?.chunks.find((c) => c.id === e.id)?.text ?? "";
		if (!e.text.trim() || e.text.trim() === before.trim()) return;
		await call(commands.saveMemoryChunkText(conv.id, e.id, e.text), src);
		await load();
	}
	async function resummarizeOne(c: SummaryChunk_Serialize) {
		chunkBusy = c.id;
		try {
			await call(commands.resummarizeMemoryChunk(conv.id, c.id), src);
		} finally {
			chunkBusy = null;
			await load();
			onchanged?.();
		}
	}
	let rewriting = $state(false);
	async function rewriteRollup() {
		rewriting = true;
		try {
			await call(commands.rewriteMemoryRollup(conv.id), src);
		} finally {
			rewriting = false;
			await load();
		}
	}
	async function undoRollup() {
		await call(commands.undoMemoryRollup(conv.id), src);
		await load();
	}

	function openMenu(e: MouseEvent) {
		const r = (e.currentTarget as HTMLElement).getBoundingClientRect();
		menu = { x: r.right, y: r.bottom + 4, align: "end" };
	}
	const menuItems = $derived<MenuItem[]>([
		{ label: $_("memoryStory.remakeBtn"), icon: RotateCcw, danger: true, disabled: running, onselect: () => void remake() },
	]);
</script>

{#if st}
	<section class="story">
		<!-- 맨 위 버튼 묶음 (M94·M95): 지금 정리 · 관계도 보기 · 기억 보드 · 메모 추가 -->
		<div class="head top">
			<div class="btn-group" role="group" aria-label={$_("memoryStory.actionsAria")}>
				<Button size="sm" variant="secondary" loading={running} disabled={running || (summaryChunks.length > 0 && st.pending === 0)} onclick={run}>
					{#snippet icon()}<Sparkles size={14} />{/snippet}
					{summaryChunks.length === 0 ? $_("memoryStory.makeBtn") : $_("memoryStory.nowBtn")}
				</Button>
				<Button
					size="sm"
					variant="secondary"
					loading={makingRelations}
					disabled={makingRelations || (!hasRelations && !last && !st.total)}
					title={!hasRelations && !last && !st.total ? $_("memoryStory.relationsNeedSummary") : undefined}
					onclick={relationsButton}
				>
					{#snippet icon()}<Network size={14} />{/snippet}
					{$_("memoryStory.relationsOpen")}
				</Button>
				{#if onopenboard}
					<Button size="sm" variant="secondary" onclick={onopenboard}>
						{#snippet icon()}<Columns3 size={14} />{/snippet}
						{$_("memoryStory.boardOpen")}
					</Button>
				{/if}
				{#if onaddnote}
					<Button size="sm" variant="secondary" onclick={onaddnote}>
						{#snippet icon()}<Plus size={14} />{/snippet}
						{$_("aiNotes.addOpen")}
					</Button>
				{/if}
			</div>
		</div>
		<div class="head">
			<span class="stat">{$_("memoryStory.status", { values: { done: st.summarized, total: st.total, next: st.untilNext } })}</span>
			{#if !st.auto}<Badge>{$_("memoryStory.autoOff")}</Badge>{/if}
			<span class="grow"></span>
			{#if summaryChunks.length}
				<IconButton size="sm" label={$_("memoryStory.moreAria")} onclick={openMenu}><Ellipsis size={16} /></IconButton>
			{/if}
		</div>
		{#if progress}<p class="note">{$_("memoryStory.progress", { values: { chunks: progress.chunks, messages: progress.messages } })}</p>
		{:else if running}<p class="note">{$_("memoryStory.running")}</p>{/if}

		{#if st.autoFailure && !running}
			<div class="warn" role="alert">
				<span>{st.autoFailure.reason ? $_("memoryStory.autoFailed", { values: { reason: st.autoFailure.reason } }) : $_("memoryStory.autoFailedEmpty")} {$_("memoryStory.autoFailedRetry", { values: { count: st.autoFailure.retryAfter } })}</span>
			</div>
		{/if}

		{#if firstStale}
		<div class="warn">
				<span>{$_("memoryStory.staleNotice", { values: { count: staleCount } })}</span>
				<Button size="sm" variant="ghost" disabled={running} onclick={() => resummarizeFrom(firstStale)}>{$_("memoryStory.resummarize")}</Button>
			</div>
		{/if}

		{#if last}
			<details class="rollup">
				<summary>
					<span class="lbl">{$_("memoryStory.rollupLabel")}</span>
					<span class="preview">{shownText(last.rollup.trim() || last.text)}</span>
				</summary>
				<div class="rollup-head">
					<span class="grow"></span>
					{#if last.prevRollup != null}<Button size="sm" variant="ghost" onclick={undoRollup}>{$_("memoryStory.undoBtn")}</Button>{/if}
					{#if plugins.on("translate") && !editing}
						<IconButton size="sm" label={memoryTranslate.show ? $_("memoryStory.showOriginal") : $_("memoryStory.translateBtn")} active={memoryTranslate.show} aria-pressed={memoryTranslate.show} onclick={() => memoryTranslate.toggle()}><Languages size={14} /></IconButton>
					{/if}
					{#if editing}
						<IconButton size="sm" label={$_("memoryStory.rollupDone")} onclick={() => (editing = false)}><Check size={16} /></IconButton>
					{:else}
						<IconButton size="sm" label={$_("memoryStory.rollupEdit")} onclick={() => (editing = true)}><Pencil size={14} /></IconButton>
					{/if}
				</div>
				{#if st.rollupOutdated && !editing}
					<div class="warn">
						<span>{$_("memoryStory.rollupOutdated")}</span>
						<Button size="sm" variant="ghost" loading={rewriting} disabled={running || rewriting} onclick={rewriteRollup}>{$_("memoryStory.rollupRewrite")}</Button>
					</div>
				{/if}
				{#if editing}
					<Textarea
						id="mem-rollup-{conv.id}"
						aria-label={$_("memoryStory.rollupLabel")}
						bind:value={rollup}
						autosize
						rows={3}
						maxRows={12}
						placeholder={$_("memoryStory.rollupPlaceholder")}
						onblur={saveRollup}
					/>
				{:else}
					<p class="rollup-text">{shownText(last.rollup.trim() || last.text)}</p>
					{#if memoryTranslate.show && memoryTranslate.busy}<p class="note">{$_("memoryStory.translating")}</p>{/if}
				{/if}
				{#if summaryChunks.length}
					<p class="sub">{$_("memoryStory.chunksHeading", { values: { count: summaryChunks.length } })}</p>
					<ol class="chunks">
						{#each summaryChunks as c (c.id)}
							<li class:stale={c.stale}>
								<div class="row">
									{#if onopen && c.msgIds[0]}
										<button type="button" class="range" onclick={() => onopen(conv.id, c.msgIds[0])}>#{c.fromSeq}–{c.toSeq}</button>
									{:else}
										<span class="range">#{c.fromSeq}–{c.toSeq}</span>
									{/if}
									{#if c.stale}<Badge tone="warning">{$_("memoryStory.stale")}</Badge>{/if}
									<span class="grow"></span>
									{#if c.stale}
										<Button size="sm" variant="ghost" loading={chunkBusy === c.id} disabled={running || !!chunkBusy} onclick={() => resummarizeOne(c)}>{$_("memoryStory.resummarizeOne")}</Button>
									{/if}
									{#if c.relations?.length}
										<IconButton size="sm" label={$_("memoryStory.relationsOpen")} onclick={() => openRelations(c.id)}><Network size={14} /></IconButton>
									{/if}
									{#if chunkEdit?.id === c.id}
										<IconButton size="sm" label={$_("memoryStory.rollupDone")} onclick={saveChunk}><Check size={16} /></IconButton>
									{:else}
										<IconButton size="sm" label={$_("memoryStory.chunkEdit")} disabled={!!chunkBusy} onclick={() => (chunkEdit = { id: c.id, text: c.text })}><Pencil size={14} /></IconButton>
									{/if}
									</div>
									{#if chunkEdit?.id === c.id}
										<Textarea id="mem-chunk-{c.id}" aria-label={$_("memoryStory.chunkEdit")} bind:value={chunkEdit.text} autosize rows={2} maxRows={10} onblur={saveChunk} />
										{#if c.stale}<p class="note">{$_("memoryStory.chunkEditStaleHint")}</p>{/if}
									{:else}
										<p>{shownText(c.text)}</p>
									{/if}
							</li>
						{/each}
					</ol>
				{/if}
			</details>
		{/if}
	</section>
	<ContextMenu at={menu} items={menuItems} onclose={() => (menu = null)} />
	{#if relOpen}
		<RelationBoard
			{conv}
			chunks={st.chunks.filter((c) => !c.stale)}
			startId={relStart}
			onopen={onopen ? (mid) => ((relOpen = false), onopen(conv.id, mid)) : undefined}
			onclose={() => (relOpen = false)}
		/>
	{/if}
{/if}

<style>
	.story {
		display: flex;
		flex-direction: column;
		gap: var(--space-2);
	}
	.head,
	.warn {
		display: flex;
		align-items: center;
		gap: var(--space-2);
		flex-wrap: wrap;
	}
	.grow {
		flex: 1;
	}
	/* 붙은 버튼 묶음: 가운데 모서리는 각지게, 테두리는 겹쳐 한 줄로 */
	.head.top {
		flex-wrap: nowrap;
		container-type: inline-size;
	}
	/* 좁은 패널에서도 한 줄: 남은 너비를 나눠 쓰고 글은 말줄임 */
	.btn-group {
		display: flex;
		flex: 1;
		min-width: 0;
	}
	.btn-group > :global(.btn) {
		flex: 1 1 0;
		min-width: 0;
		padding-inline: var(--space-2);
	}
	/* 좁으면 아이콘을 빼고 글만 */
	@container (max-width: 340px) {
		.btn-group > :global(.btn) {
			padding-inline: var(--space-1);
		}
		.btn-group > :global(.btn .icon) {
			display: none;
		}
	}
	.btn-group > :global(.btn .label) {
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
	}
	.btn-group > :global(.btn:not(:first-child)) {
		border-top-left-radius: 0;
		border-bottom-left-radius: 0;
		margin-left: -1px;
	}
	.btn-group > :global(.btn:not(:last-child)) {
		border-top-right-radius: 0;
		border-bottom-right-radius: 0;
	}
	.btn-group > :global(.btn:hover),
	.btn-group > :global(.btn:focus-visible) {
		position: relative;
		z-index: 1;
	}
	.stat,
	.note {
		font-size: var(--text-xs);
		color: var(--text-muted);
		font-variant-numeric: tabular-nums;
		margin: 0;
	}
	.warn {
		font-size: var(--text-xs);
		color: var(--warning);
		justify-content: space-between;
	}
	.rollup summary {
		cursor: pointer;
		display: flex;
		gap: var(--space-2);
		align-items: baseline;
		font-size: var(--text-sm);
		list-style: none;
	}
	.rollup summary::-webkit-details-marker {
		display: none;
	}
	.rollup .lbl {
		flex: none;
		color: var(--text-muted);
	}
	.rollup .lbl::before {
		content: "▸ ";
	}
	.rollup[open] .lbl::before {
		content: "▾ ";
	}
	.rollup .preview {
		min-width: 0;
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
		color: var(--text-faint);
	}
	.rollup[open] .preview {
		display: none;
	}
	.rollup-head {
		display: flex;
		align-items: center;
		gap: var(--space-1);
		margin-top: var(--space-1);
	}
	.rollup-text {
		margin: 0;
		font-size: var(--text-sm);
		white-space: pre-wrap;
		overflow-wrap: anywhere;
	}
	.sub {
		margin: var(--space-3) 0 var(--space-1);
		font-size: var(--text-xs);
		color: var(--text-muted);
	}
	.chunks {
		list-style: none;
		padding: 0;
		margin: 0;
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
		flex-wrap: wrap;
		align-items: center;
		gap: var(--space-1) var(--space-2);
	}
	.range {
		flex-shrink: 0;
		white-space: nowrap;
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
</style>
