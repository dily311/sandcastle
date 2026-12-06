<script lang="ts">
	// 기억 보드 (칸반): 승격 상태(공유 · 승격 후보 · 로컬 · 강등됨)별 열에 기억 카드를 쌓는다.
	// 카드를 다른 열로 끌어 놓거나(데스크톱) 카드의 '옮기기' 목록으로(터치) 승격·강등. 막힌 전이(공유/강등 → 후보)는 미리 막는다.
	// 잠긴 기억에 온 수정 제안은 대상 카드 바로 아래에 붙는다
	import { onMount } from "svelte";
	import { _ } from "svelte-i18n";
	import { Check, RefreshCw, X } from "@lucide/svelte";
	import type { MemoryNode, MemoryProposal, MemorySubjectType, PromotionState } from "$ipc/bindings";
	import { Badge, Button, IconButton } from "$shared/ui";
	import { call, commands } from "$shared/ipc/client";
	import { toasts } from "$shared/stores/toast.svelte";
	import MemoryNodeCard from "./MemoryNodeCard.svelte";
	import { BOARD_COLUMNS, groupByPromotion, isPromotionTransitionAllowed } from "./boardLayout";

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
	let rebuilding = $state(false);
	let dragging = $state<MemoryNode | null>(null);
	let dropTarget = $state<PromotionState | null>(null);

	const columns = $derived(groupByPromotion(nodes));
	const proposalsByTarget = $derived.by(() => {
		const m = new Map<string, MemoryProposal[]>();
		for (const p of proposals) m.set(p.targetNodeId, [...(m.get(p.targetNodeId) ?? []), p]);
		return m;
	});

	/** 목록 필터와 상관없이 이 대화의 활성·대체 기억 전부와 연결된 상대의 공유 기억 */
	async function load() {
		nodes = await call(commands.listMemoryGraphNodes(conversationId, null, null, null, null), { ...src, silent: true }).catch(() => [] as MemoryNode[]);
	}
	async function refreshBoth() {
		await Promise.all([load(), onchanged()]);
	}
	$effect(() => {
		void conversationId;
		void load();
	});

	// 모달: 열 때 첫 버튼으로 포커스, 닫을 때 원래 자리로 (Q6)
	onMount(() => {
		const prevFocus = document.activeElement instanceof HTMLElement ? document.activeElement : null;
		dialogEl?.querySelector<HTMLElement>("button")?.focus();
		return () => prevFocus?.focus();
	});

	async function move(node: MemoryNode, to: PromotionState) {
		if (to === node.promotion) return;
		if (!isPromotionTransitionAllowed(node.promotion, to)) {
			toasts.info($_("extraTools.mgBoardForbidden"));
			return;
		}
		await call(commands.setMemoryGraphPromotion(node.id, node.rev, to), src);
		await refreshBoth();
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
	function onDragOver(col: PromotionState, e: DragEvent) {
		if (!dragging || !isPromotionTransitionAllowed(dragging.promotion, col)) return;
		e.preventDefault();
		if (e.dataTransfer) e.dataTransfer.dropEffect = "move";
		dropTarget = col;
	}
	function onDragLeave(col: PromotionState, e: DragEvent) {
		const next = e.relatedTarget as Node | null;
		if (next && (e.currentTarget as HTMLElement).contains(next)) return;
		if (dropTarget === col) dropTarget = null;
	}
	async function onDrop(col: PromotionState, e: DragEvent) {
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
				locked: null,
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

	function promoLabel(state: PromotionState): string {
		const map: Record<PromotionState, string> = {
			shared: $_("extraTools.mgPromoShared"),
			candidate: $_("extraTools.mgPromoCandidate"),
			local: $_("extraTools.mgPromoLocal"),
			demoted: $_("extraTools.mgPromoDemoted"),
		};
		return map[state];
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
	<header class="board-bar">
		<div class="bar-left">
			<h3>{$_("extraTools.mgBoardTitle")}</h3>
			<span class="hint">{$_("extraTools.mgBoardHint")}</span>
		</div>
		<div class="bar-right">
			<Button size="sm" variant="ghost" loading={rebuilding} onclick={rebuildIndex}>
				{#snippet icon()}<RefreshCw size={14} />{/snippet}
				{$_("extraTools.mgBoardRebuildBtn")}
			</Button>
			<IconButton size="sm" label={$_("extraTools.mgBoardCloseAria")} onclick={onclose}><X /></IconButton>
		</div>
	</header>

	<div class="board">
		{#each BOARD_COLUMNS as col (col)}
			{@const items = columns[col]}
			{@const blocked = dragging !== null && !isPromotionTransitionAllowed(dragging.promotion, col)}
			<section
				class="column"
				data-col={col}
				class:drop={dropTarget === col && dragging?.promotion !== col}
				class:blocked
				aria-label={promoLabel(col)}
				ondragover={(e) => onDragOver(col, e)}
				ondragleave={(e) => onDragLeave(col, e)}
				ondrop={(e) => onDrop(col, e)}
			>
				<header class="col-head">
					<span class="col-title">{promoLabel(col)}</span>
					<span class="col-count">{items.length}</span>
				</header>
				<div class="col-body">
					{#each items as node (node.id)}
						<div class="slot" class:lifted={dragging?.id === node.id}>
							<MemoryNodeCard
								{node}
								{conversationId}
								{promoLabel}
								ondragstart={(e) => onDragStart(node, e)}
								ondragend={onDragEnd}
								onsaveedit={(content, keywords, subjectType) => saveEdit(node, content, keywords, subjectType)}
								ontogglepin={() => togglePin(node)}
								ontogglelock={() => toggleLock(node)}
								onpromote={(t) => move(node, t)}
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
	.column[data-col="shared"] {
		border-top: 3px solid var(--accent);
	}
	.column[data-col="candidate"] {
		border-top: 3px solid var(--warning);
	}
	.column.drop {
		border-color: var(--accent);
		background: var(--accent-soft);
	}
	.column.blocked {
		opacity: 0.5;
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
</style>
