<script lang="ts">
	// 기억 보드 (칸반): 무엇에 대한 기억인지(인물 · 사건 · 아이템 · 장소 · 단체 · 개념 · 기타)별 열에 기억 카드를 쌓는다.
	// 카드를 다른 열로 끌어 놓거나(데스크톱) 카드의 '옮기기' 목록으로(터치) 다시 분류한다.
	// 잠긴 기억에 온 수정 제안은 대상 카드 바로 아래에 붙는다. 머리줄을 잡으면 창 제목줄처럼 창을 옮긴다 (M95)
	import { onMount } from "svelte";
	import { _ } from "svelte-i18n";
	import { BookPlus, Check, RefreshCw, X } from "@lucide/svelte";
	import type { MemoryNode, MemoryProposal, MemorySubjectType, WorldInfoBook } from "$ipc/bindings";
	import { Badge, Button, IconButton, Select } from "$shared/ui";
	import { call, commands } from "$shared/ipc/client";
	import { toasts } from "$shared/stores/toast.svelte";
	import { library } from "$features/character/library.svelte";
	import MemoryNodeCard from "./MemoryNodeCard.svelte";
	import { BOARD_COLUMNS, entityLoreContent, groupByEntity, groupBySubject, type MemoryEntity } from "./boardLayout";

	let {
		conversationId,
		proposals,
		onchanged,
		onopen,
		onclose,
	}: {
		conversationId: string;
		proposals: MemoryProposal[];
		onchanged: () => Promise<void>;
		onopen: (conversationId: string, messageId: string) => void;
		onclose: () => void;
	} = $props();

	const src = { source: "memory_graph" };

	let dialogEl = $state<HTMLDivElement | null>(null);
	let nodes = $state<MemoryNode[]>([]);
	/** 처음 불러오기 전에는 "기억 없음" 안내를 띄우지 않음 */
	let loaded = $state(false);
	let rebuilding = $state(false);
	let dragging = $state<MemoryNode | null>(null);
	let dropTarget = $state<MemorySubjectType | null>(null);

	const source = $derived(library.conversation(conversationId));
	const root = $derived(source?.hostConversationId ?? conversationId);
	const contexts = $derived(library.conversations.filter(c => c.id === root || c.hostConversationId === root));
	let selected = $state("");
	const target = $derived(contexts.find(c => c.id === selected)?.id ?? conversationId);
	let pending = $state(false);
	let loadVersion = 0;
	const columns = $derived(groupBySubject(nodes));

	// ---- 항목(위키) 보기 (M87): 같은 키워드를 가진 기억을 한 항목으로, 로어북 항목으로 옮기기 ----
	let view = $state<"columns" | "entities">("columns");
	const entities = $derived(groupByEntity(nodes));
	let entityName = $state<string | null>(null);
	const entity = $derived(entities.find((e) => e.name === entityName) ?? entities[0] ?? null);
	let books = $state<WorldInfoBook[]>([]);
	let bookId = $state("");
	let promoting = $state(false);
	/** 로어북 목록은 이 대화 캐릭터와 이어진 것만 (M95) */
	async function openEntities() {
		view = "entities";
		if (books.length) return;
		const linked = new Set(library.character(library.conversation(conversationId)?.characterId)?.worldInfoIds ?? []);
		const all = await call(commands.getAllWorldinfoBooks(), { ...src, silent: true }).catch(() => [] as WorldInfoBook[]);
		books = all.filter((b) => linked.has(b.id));
		bookId = books[0]?.id ?? "";
	}
	async function promote(e: MemoryEntity) {
		if (!bookId || promoting) return;
		promoting = true;
		try {
			await call(
				commands.upsertWorldinfoEntry({
					id: null,
					bookId,
					keys: [e.name],
					secondaryKeys: [],
					content: entityLoreContent(e),
					enabled: true,
					priority: 100,
					constant: false,
					comment: e.name,
					category: "",
				}),
				src,
			);
			toasts.success($_("extraTools.mgEntityPromoted", { values: { name: e.name, book: books.find((b) => b.id === bookId)?.name ?? "" } }));
		} finally {
			promoting = false;
		}
	}
	const proposalsByTarget = $derived.by(() => {
		const m = new Map<string, MemoryProposal[]>();
		for (const p of proposals) m.set(p.targetNodeId, [...(m.get(p.targetNodeId) ?? []), p]);
		return m;
	});

	/** 목록 필터와 상관없이 이 대화와 이어진 대화(대화방 폰 ↔ 호스트)의 기억 전부 */
	async function load() {
		const version = ++loadVersion;
		const [next, status] = await Promise.all([
			call(commands.listMemoryGraphNodes(target, null, null), { ...src, silent: true }).catch(() => [] as MemoryNode[]),
			call(commands.timelinePhone(target, null), { ...src, silent: true }).catch(() => null),
		]);
		if (version !== loadVersion) return;
		nodes = next;
		pending = (status as { policyPending?: boolean } | null)?.policyPending === true;
		loaded = true;
	}
	async function refreshBoth() {
		await Promise.all([load(), onchanged()]);
	}
	$effect(() => {
		void target;
		nodes = [];
		loaded = false;
		void load();
	});

	// 모달: 열 때 첫 버튼으로 포커스, 닫을 때 원래 자리로 (Q6)
	onMount(() => {
		const prevFocus = document.activeElement instanceof HTMLElement ? document.activeElement : null;
		dialogEl?.querySelector<HTMLElement>("button")?.focus();
		return () => prevFocus?.focus();
	});

	/** 다른 열로 = 다시 분류. 잠금은 그대로 (편집은 기본으로 잠그므로 지금 값을 넘김) */
	async function move(node: MemoryNode, to: MemorySubjectType) {
		if (to === node.subjectType) return;
		await saveEdit(node, node.content, node.keywords, to);
	}

	function onDragStart(node: MemoryNode, e: DragEvent) {
		dragging = node;
		if (e.dataTransfer) {
			e.dataTransfer.effectAllowed = "move";
			e.dataTransfer.setData("text/plain", node.id);
		}
	}
	function onDragEnd() {
		dragging = null;
		dropTarget = null;
	}
	function onDragOver(col: MemorySubjectType, e: DragEvent) {
		if (!dragging) return;
		e.preventDefault();
		if (e.dataTransfer) e.dataTransfer.dropEffect = "move";
		dropTarget = col;
	}
	function onDragLeave(col: MemorySubjectType, e: DragEvent) {
		const next = e.relatedTarget as Node | null;
		if (next && (e.currentTarget as HTMLElement).contains(next)) return;
		if (dropTarget === col) dropTarget = null;
	}
	async function onDrop(col: MemorySubjectType, e: DragEvent) {
		e.preventDefault();
		const node = dragging;
		onDragEnd();
		if (node) await move(node, col);
	}

	async function saveEdit(node: MemoryNode, content: string, keywords: string[], subjectType: MemorySubjectType) {
		await call(
			commands.editMemoryGraphNode({
				nodeId: node.id,
				expectedRev: node.rev,
				content,
				type: null,
				subjectType,
				keywords,
				pinned: null,
				locked: node.locked,
				updateValidity: false,
				validFromReal: null,
				validUntilReal: null,
				validFromStory: null,
				validUntilStory: null,
			}),
			src,
		);
		await refreshBoth();
	}
	async function togglePin(node: MemoryNode) {
		await call(commands.setMemoryGraphFlags(node.id, node.rev, !node.pinned, null), src);
		await refreshBoth();
	}
	async function toggleLock(node: MemoryNode) {
		await call(commands.setMemoryGraphFlags(node.id, node.rev, null, !node.locked), src);
		await refreshBoth();
	}
	async function deleteNode(node: MemoryNode) {
		await call(commands.tombstoneMemoryGraphNode(node.id, node.rev), src);
		await refreshBoth();
	}
	async function acceptProposal(id: string) {
		await call(commands.acceptMemoryGraphProposal(id), src);
		await refreshBoth();
	}
	async function rejectProposal(id: string) {
		await call(commands.rejectMemoryGraphProposal(id), src);
		await refreshBoth();
	}
	async function rebuildIndex() {
		if (rebuilding) return;
		rebuilding = true;
		try {
			const count = await call(commands.rebuildMemoryGraphIndex(), src);
			toasts.success($_("extraTools.mgBoardRebuildDone", { values: { count } }));
		} finally {
			rebuilding = false;
		}
	}

	function proposalKindLabel(kind: MemoryProposal["kind"]): string {
		return kind === "contradicts" ? $_("extraTools.mgProposalKindContradicts") : $_("extraTools.mgProposalKindUpdates");
	}
	function subjectLabel(st: MemorySubjectType): string {
		const map: Record<MemorySubjectType, string> = {
			person: $_("extraTools.mgSubjectPerson"),
			event: $_("extraTools.mgSubjectEvent"),
			item: $_("extraTools.mgSubjectItem"),
			place: $_("extraTools.mgSubjectPlace"),
			group: $_("extraTools.mgSubjectGroup"),
			concept: $_("extraTools.mgSubjectConcept"),
			unknown: $_("extraTools.mgSubjectUnknown"),
		};
		return map[st];
	}

	function onKeydown(e: KeyboardEvent) {
		if (e.key === "Escape") {
			onclose();
			return;
		}
		// 모달 포커스 트랩 (Q6)
		if (e.key === "Tab" && dialogEl) {
			const focusables = [
				...dialogEl.querySelectorAll<HTMLElement>("button:not([disabled]), input:not([disabled]), select:not([disabled]), textarea:not([disabled]), [tabindex]:not([tabindex='-1'])"),
			];
			if (focusables.length === 0) return;
			const first = focusables[0];
			const last = focusables[focusables.length - 1];
			if (e.shiftKey && document.activeElement === first) {
				e.preventDefault();
				last.focus();
			} else if (!e.shiftKey && document.activeElement === last) {
				e.preventDefault();
				first.focus();
			}
		}
	}

	function portal(node: HTMLElement) {
		document.body.appendChild(node);
		return { destroy: () => node.remove() };
	}
</script>

<svelte:window onkeydown={onKeydown} />

<div use:portal bind:this={dialogEl} class="board-backdrop" role="dialog" aria-modal="true" aria-label={$_("extraTools.mgBoardTitle")}>
	<header class="board-bar" data-tauri-drag-region>
		<div class="bar-left" data-tauri-drag-region>
			<h3 data-tauri-drag-region>{$_("extraTools.mgBoardTitle")}</h3>
			<span class="hint" data-tauri-drag-region>{$_("extraTools.mgBoardHint")}</span>
		</div>
		{#if contexts.length > 1}
			<Select value={target} aria-label={$_("storyTimeline.context")}
				options={contexts.map(c => ({ value: c.id, label: (c.id === root ? $_("storyTimeline.chat") : $_("storyTimeline.phone")) + " · " + c.title }))}
				onchange={(event) => (selected = event.currentTarget.value)} />
		{/if}
		<div class="bar-right">
			<div class="view-switch" role="group" aria-label={$_("extraTools.mgViewAria")}>
				<Button size="sm" variant={view === "columns" ? "secondary" : "ghost"} aria-pressed={view === "columns"} onclick={() => (view = "columns")}>{$_("extraTools.mgViewColumns")}</Button>
				<Button size="sm" variant={view === "entities" ? "secondary" : "ghost"} aria-pressed={view === "entities"} onclick={openEntities}>{$_("extraTools.mgViewEntities")}</Button>
			</div>
			<Button size="sm" variant="ghost" loading={rebuilding} onclick={rebuildIndex}>
				{#snippet icon()}<RefreshCw size={14} />{/snippet}
				{$_("extraTools.mgBoardRebuildBtn")}
			</Button>
			<IconButton size="sm" label={$_("extraTools.mgBoardCloseAria")} onclick={onclose}><X /></IconButton>
		</div>
	</header>
	{#if pending}<p class="hint" role="status">{$_("storyTimeline.pending")}</p>{/if}

	{#if view === "entities"}
		<div class="entities">
			{#if entities.length === 0}
				<p class="empty">{$_("extraTools.mgEntityEmpty")}</p>
			{:else}
				<ul class="entity-list" aria-label={$_("extraTools.mgViewEntities")}>
					{#each entities as e (e.name)}
						<li>
							<button type="button" class="entity-item" class:on={entity?.name === e.name} aria-current={entity?.name === e.name} onclick={() => (entityName = e.name)}>
								<span class="entity-name">{e.name}</span>
								<span class="entity-meta">{subjectLabel(e.subject)} · {e.nodes.length}</span>
							</button>
						</li>
					{/each}
				</ul>
				{#if entity}
					<section class="entity-page" aria-label={entity.name}>
						<header class="entity-head">
							<h4>{entity.name}</h4>
							<Badge>{subjectLabel(entity.subject)}</Badge>
						</header>
						<!-- 항목에서도 바로 고치기·고정·잠금·지우기 (M95) -->
						<div class="entity-facts">
							{#each entity.nodes as n (n.id)}
								<MemoryNodeCard
									node={n}
									conversationId={target}
									ondragstart={() => {}}
									ondragend={() => {}}
									onsaveedit={(content, keywords, subjectType) => saveEdit(n, content, keywords, subjectType)}
									ontogglepin={() => togglePin(n)}
									ontogglelock={() => toggleLock(n)}
									onmove={(t) => move(n, t)}
									ondelete={() => deleteNode(n)}
									onopen={(cid, mid) => {
										onclose();
										onopen(cid, mid);
									}}
								/>
							{/each}
						</div>
						<div class="entity-promote">
							{#if books.length}
								<Select value={bookId} options={books.map((b) => ({ value: b.id, label: b.name }))} aria-label={$_("extraTools.mgEntityBookAria")} onchange={(ev) => (bookId = ev.currentTarget.value)} />
								<Button size="sm" loading={promoting} disabled={!bookId} onclick={() => entity && promote(entity)}>
									{#snippet icon()}<BookPlus size={14} />{/snippet}
									{$_("extraTools.mgEntityPromote")}
								</Button>
							{:else}
								<p class="empty">{$_("extraTools.mgEntityNoBooks")}</p>
							{/if}
						</div>
						<p class="hint">{$_("extraTools.mgEntityPromoteHint")}</p>
					</section>
				{/if}
			{/if}
		</div>
	{:else if loaded && nodes.length === 0}
		<!-- 기억이 하나도 없으면 빈 칸 다섯 줄 대신 안내 하나 (M96-6) -->
		<p class="board-empty">{$_("extraTools.mgBoardAllEmpty")}</p>
	{:else}
	<div class="board">
		{#each BOARD_COLUMNS as col (col)}
			{@const items = columns[col]}
			<section
				class="column"
				data-col={col}
				class:drop={dropTarget === col && dragging?.subjectType !== col}
				aria-label={subjectLabel(col)}
				ondragover={(e) => onDragOver(col, e)}
				ondragleave={(e) => onDragLeave(col, e)}
				ondrop={(e) => onDrop(col, e)}
			>
				<header class="col-head">
					<span class="col-title">{subjectLabel(col)}</span>
					<span class="col-count">{items.length}</span>
				</header>
				<div class="col-body">
					{#each items as node (node.id)}
						<div class="slot" class:lifted={dragging?.id === node.id}>
							<MemoryNodeCard
								{node}
								conversationId={target}
								ondragstart={(e) => onDragStart(node, e)}
								ondragend={onDragEnd}
								onsaveedit={(content, keywords, subjectType) => saveEdit(node, content, keywords, subjectType)}
								ontogglepin={() => togglePin(node)}
								ontogglelock={() => toggleLock(node)}
								onmove={(t) => move(node, t)}
								ondelete={() => deleteNode(node)}
								onopen={(cid, mid) => {
									onclose();
									onopen(cid, mid);
								}}
							/>
							{#each proposalsByTarget.get(node.id) ?? [] as p (p.id)}
								<div class="proposal">
									<div class="proposal-head">
										<Badge tone="warning">{$_("extraTools.mgBoardGhostTitle")}</Badge>
										<span class="proposal-kind">{proposalKindLabel(p.kind)}</span>
										{#if p.proposedSubjectType}<Badge>{subjectLabel(p.proposedSubjectType)}</Badge>{/if}
									</div>
									<p class="proposal-text">{p.proposedContent}</p>
									<div class="proposal-acts">
										<Button size="sm" variant="primary" onclick={() => acceptProposal(p.id)}>
											{#snippet icon()}<Check size={13} />{/snippet}
											{$_("extraTools.mgProposalAccept")}
										</Button>
										<Button size="sm" variant="ghost" onclick={() => rejectProposal(p.id)}>
											{#snippet icon()}<X size={13} />{/snippet}
											{$_("extraTools.mgProposalReject")}
										</Button>
									</div>
								</div>
							{/each}
						</div>
					{:else}
						<p class="empty">{dropTarget === col ? $_("extraTools.mgBoardDropHere") : $_("extraTools.mgBoardEmpty")}</p>
					{/each}
				</div>
			</section>
		{/each}
	</div>
	{/if}
</div>

<style>
	.board-backdrop {
		position: fixed;
		inset: 0;
		z-index: var(--z-viewer);
		display: flex;
		flex-direction: column;
		background: var(--bg);
		color: var(--text);
	}
	.board-bar {
		display: flex;
		align-items: center;
		justify-content: space-between;
		gap: var(--space-3);
		padding: var(--space-2) var(--space-4);
		border-bottom: 1px solid var(--border);
		background: var(--surface);
		flex-shrink: 0;
	}
	.bar-left {
		display: flex;
		align-items: baseline;
		gap: var(--space-3);
		min-width: 0;
	}
	.bar-left h3 {
		margin: 0;
		font-size: var(--text-md);
		white-space: nowrap;
	}
	.hint {
		font-size: var(--text-xs);
		color: var(--text-muted);
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
	}
	.bar-right {
		display: flex;
		align-items: center;
		gap: var(--space-1);
		flex-shrink: 0;
	}
	.view-switch {
		display: flex;
		gap: var(--space-1);
	}
	.entities {
		flex: 1;
		min-height: 0;
		display: grid;
		grid-template-columns: minmax(12rem, 18rem) 1fr;
		gap: var(--space-3);
		padding: var(--space-3);
	}
	.entity-list {
		list-style: none;
		margin: 0;
		padding: 0;
		overflow-y: auto;
		display: flex;
		flex-direction: column;
		gap: var(--space-1);
	}
	.entity-item {
		width: 100%;
		display: flex;
		align-items: baseline;
		justify-content: space-between;
		gap: var(--space-2);
		padding: var(--space-2) var(--space-3);
		border: 1px solid transparent;
		border-radius: var(--radius-md);
		background: none;
		color: var(--text);
		text-align: left;
		cursor: pointer;
	}
	.entity-item:hover {
		background: var(--surface-hover);
	}
	.entity-item.on {
		border-color: var(--border-strong);
		background: var(--surface-active);
	}
	.entity-name {
		font-weight: 600;
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
	}
	.entity-meta {
		flex-shrink: 0;
		font-size: var(--text-xs);
		color: var(--text-muted);
	}
	.entity-page {
		min-width: 0;
		overflow-y: auto;
		display: flex;
		flex-direction: column;
		gap: var(--space-3);
	}
	.entity-head {
		display: flex;
		align-items: center;
		gap: var(--space-2);
	}
	.entity-head h4 {
		margin: 0;
	}
	.entity-facts {
		display: grid;
		grid-template-columns: repeat(auto-fill, minmax(16rem, 1fr));
		gap: var(--space-2);
	}
	.entity-promote {
		display: flex;
		flex-wrap: wrap;
		align-items: center;
		gap: var(--space-2);
	}
	.empty {
		color: var(--text-muted);
		margin: 0;
	}
	@media (max-width: 640px) {
		.entities {
			grid-template-columns: 1fr;
			grid-template-rows: auto 1fr;
		}
		.entity-list {
			max-height: 30vh;
		}
	}
	.board {
		flex: 1;
		min-height: 0;
		display: grid;
		grid-auto-flow: column;
		grid-auto-columns: minmax(16rem, 1fr);
		gap: var(--space-3);
		padding: var(--space-3);
		overflow-x: auto;
		scroll-snap-type: x proximity;
		background: var(--bg-sunken);
	}
	.column {
		display: flex;
		flex-direction: column;
		min-height: 0;
		border-radius: var(--radius-lg);
		border: 1px solid var(--border);
		background: var(--bg);
		scroll-snap-align: start;
		transition: border-color var(--duration-fast) var(--ease), background var(--duration-fast) var(--ease), opacity var(--duration-fast) var(--ease);
	}
	.column.drop {
		border-color: var(--accent);
		background: var(--accent-soft);
	}
	.col-head {
		display: flex;
		align-items: center;
		justify-content: space-between;
		gap: var(--space-2);
		padding: var(--space-2) var(--space-3);
		border-bottom: 1px solid var(--border);
	}
	.col-title {
		font-size: var(--text-sm);
		font-weight: 600;
	}
	.col-count {
		font-size: var(--text-xs);
		color: var(--text-muted);
		font-variant-numeric: tabular-nums;
	}
	.col-body {
		flex: 1;
		min-height: 0;
		overflow-y: auto;
		display: flex;
		flex-direction: column;
		gap: var(--space-2);
		padding: var(--space-2);
	}
	.slot {
		display: flex;
		flex-direction: column;
		gap: var(--space-1);
	}
	.slot.lifted {
		opacity: 0.45;
	}
	.empty {
		margin: var(--space-4) 0;
		text-align: center;
		font-size: var(--text-xs);
		color: var(--text-faint);
	}
	.proposal {
		display: flex;
		flex-direction: column;
		gap: var(--space-2);
		margin-left: var(--space-3);
		padding: var(--space-2) var(--space-3);
		border-radius: var(--radius-md);
		border: 1.5px dashed var(--warning);
		background: var(--surface);
	}
	.proposal-head {
		display: flex;
		align-items: center;
		gap: var(--space-2);
		flex-wrap: wrap;
	}
	.proposal-kind {
		font-size: var(--text-xs);
		color: var(--text-muted);
	}
	.proposal-text {
		margin: 0;
		font-size: var(--text-xs);
		line-height: var(--leading-tight);
	}
	.proposal-acts {
		display: flex;
		justify-content: flex-end;
		gap: var(--space-2);
	}
	.board-empty {
		flex: 1;
		display: grid;
		place-items: center;
		padding: var(--space-6);
		color: var(--text-muted);
		text-align: center;
	}
</style>
