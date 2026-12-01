<script lang="ts">
	import { _ } from "svelte-i18n";
	// 메모리 캔버스 UI (5-P-5, ADR-042):
	// - SVG 엣지 + HTML 카드(텍스트 선택·인라인 편집·키보드 접근성·tokens.css 일관성)
	// - 월드 좌표(canvasX, canvasY) + 단일 컨테이너 transform(pan/zoom)
	// - 줌아웃 LOD(zoom < 0.45 -> 경량 점) + 뷰포트 컬링
	// - 두 노드 연결(user_linked), 승격 영역 드래그(Shared/Candidate/Local/Demoted), 잠긴 노드 고스트 제안 카드
	import { Check, Maximize2, RefreshCw, X, ZoomIn, ZoomOut } from "@lucide/svelte";
	import type { MemoryEdge, MemoryNode, MemoryProposal, PromotionState } from "$ipc/bindings";
	import { Badge, Button, IconButton } from "$shared/ui";
	import { call, commands } from "$shared/ipc/client";
	import { toasts } from "$shared/stores/toast.svelte";
	import MemoryNodeCard from "./MemoryNodeCard.svelte";
	import {
		CARD_HEIGHT,
		CARD_WIDTH,
		cardCenter,
		computeGhostPosition,
		cullVisibleEdges,
		cullVisibleNodes,
		edgeBezierPath,
		fitCameraToNodes,
		isDotLod,
		PROMOTION_BANDS,
		promotionZoneAtX,
		resolveNodePositions,
		screenToWorld,
		zoomAtPoint,
		type CanvasCamera,
		type WorldPoint,
	} from "./canvasLayout";

	let {
		conversationId,
		nodes,
		proposals,
		onchanged,
		onopen,
		onclose,
	}: {
		conversationId: string;
		nodes: MemoryNode[];
		proposals: MemoryProposal[];
		onchanged: () => Promise<void>;
		onopen: (conversationId: string, messageId: string) => void;
		onclose: () => void;
	} = $props();

	const src = { source: "memory_graph" };

	let stageEl = $state<HTMLDivElement | null>(null);
	let viewportW = $state(1000);
	let viewportH = $state(680);
	let cam = $state<CanvasCamera>({ panX: 520, panY: 72, zoom: 0.9 });
	let edges = $state<MemoryEdge[]>([]);
	let selectedId = $state<string | null>(null);
	let connectingFromId = $state<string | null>(null);
	let pointerWorld = $state<WorldPoint | null>(null);
	let rebuilding = $state(false);

	// 드래그 중 임시 위치 오버라이드 (낙관적 부드러운 이동)
	let dragOverrides = $state<Record<string, WorldPoint>>({});
	let draggingNodeId = $state<string | null>(null);
	let dragOffsetWorld = $state<WorldPoint>({ x: 0, y: 0 });
	let panning = $state(false);
	let panStartScreen = $state<WorldPoint>({ x: 0, y: 0 });
	let panStartCam = $state<WorldPoint>({ x: 0, y: 0 });

	const activeNodes = $derived(nodes.filter((n) => n.lifecycle !== "tombstoned"));

	const positions = $derived.by(() => {
		const base = resolveNodePositions(activeNodes);
		for (const [id, pt] of Object.entries(dragOverrides)) {
			base.set(id, pt);
		}
		return base;
	});

	const dotMode = $derived(isDotLod(cam.zoom));
	const visibleNodes = $derived(cullVisibleNodes(activeNodes, positions, cam, viewportW, viewportH));
	const visibleNodeIds = $derived(new Set(visibleNodes.map((n) => n.id)));
	const visibleEdges = $derived(cullVisibleEdges(edges, visibleNodeIds));

	const ghostCards = $derived.by(() => {
		const byTarget = new Map<string, number>();
		const out: Array<{ proposal: MemoryProposal; pos: WorldPoint; targetPos: WorldPoint }> = [];
		for (const p of proposals) {
			const targetPos = positions.get(p.targetNodeId);
			if (!targetPos) continue;
			const idx = byTarget.get(p.targetNodeId) ?? 0;
			byTarget.set(p.targetNodeId, idx + 1);
			out.push({ proposal: p, pos: computeGhostPosition(targetPos, idx), targetPos });
		}
		return out;
	});

	async function loadEdges() {
		edges = await call(commands.listMemoryGraphEdges(conversationId), { ...src, silent: true }).catch(() => [] as MemoryEdge[]);
	}

	function measureViewport() {
		if (!stageEl) return;
		const r = stageEl.getBoundingClientRect();
		viewportW = Math.max(300, r.width);
		viewportH = Math.max(240, r.height);
	}

	$effect(() => {
		void conversationId;
		void loadEdges();
	});

	$effect(() => {
		if (!stageEl) return;
		measureViewport();
		const ro = new ResizeObserver(() => measureViewport());
		ro.observe(stageEl);
		return () => ro.disconnect();
	});

	function fitAll() {
		measureViewport();
		cam = fitCameraToNodes(positions, viewportW, viewportH);
	}

	function onWheel(e: WheelEvent) {
		e.preventDefault();
		if (!stageEl) return;
		const r = stageEl.getBoundingClientRect();
		const factor = e.deltaY < 0 ? 1.12 : 1 / 1.12;
		cam = zoomAtPoint(cam, factor, e.clientX - r.left, e.clientY - r.top);
	}

	function startPan(e: PointerEvent) {
		if (e.button !== 0) return;
		panning = true;
		panStartScreen = { x: e.clientX, y: e.clientY };
		panStartCam = { x: cam.panX, y: cam.panY };
		selectedId = null;
	}

	function startCardDrag(node: MemoryNode, e: PointerEvent) {
		if (!stageEl) return;
		const r = stageEl.getBoundingClientRect();
		const w = screenToWorld(e.clientX - r.left, e.clientY - r.top, cam);
		const pos = positions.get(node.id) ?? { x: 0, y: 0 };
		draggingNodeId = node.id;
		dragOffsetWorld = { x: w.x - pos.x, y: w.y - pos.y };
	}

	function onPointerMove(e: PointerEvent) {
		if (!stageEl) return;
		const r = stageEl.getBoundingClientRect();
		const sx = e.clientX - r.left;
		const sy = e.clientY - r.top;
		if (connectingFromId) {
			pointerWorld = screenToWorld(sx, sy, cam);
		}
		if (draggingNodeId) {
			const w = screenToWorld(sx, sy, cam);
			dragOverrides = {
				...dragOverrides,
				[draggingNodeId]: { x: w.x - dragOffsetWorld.x, y: w.y - dragOffsetWorld.y },
			};
			return;
		}
		if (panning) {
			cam = {
				...cam,
				panX: panStartCam.x + (e.clientX - panStartScreen.x),
				panY: panStartCam.y + (e.clientY - panStartScreen.y),
			};
		}
	}

	async function onPointerUp() {
		panning = false;
		if (!draggingNodeId) return;
		const id = draggingNodeId;
		draggingNodeId = null;
		const finalPos = dragOverrides[id];
		if (!finalPos) return;
		const node = activeNodes.find((n) => n.id === id);
		try {
			await call(commands.updateMemoryGraphPosition(id, finalPos.x, finalPos.y), { ...src, silent: true });
			if (node) {
				const targetZone = promotionZoneAtX(finalPos.x + CARD_WIDTH / 2);
				if (targetZone !== node.promotion) {
					await call(commands.setMemoryGraphPromotion(node.id, node.rev, targetZone), src);
				}
			}
			await onchanged();
		} finally {
			const next = { ...dragOverrides };
			delete next[id];
			dragOverrides = next;
		}
	}

	async function nudgeNode(node: MemoryNode, dx: number, dy: number) {
		const pos = positions.get(node.id) ?? { x: 0, y: 0 };
		const nx = pos.x + dx;
		const ny = pos.y + dy;
		dragOverrides = { ...dragOverrides, [node.id]: { x: nx, y: ny } };
		await call(commands.updateMemoryGraphPosition(node.id, nx, ny), { ...src, silent: true });
		await onchanged();
		const next = { ...dragOverrides };
		delete next[node.id];
		dragOverrides = next;
	}

	async function completeConnect(targetId: string) {
		const fromId = connectingFromId;
		connectingFromId = null;
		pointerWorld = null;
		if (!fromId || fromId === targetId) return;
		await call(commands.upsertMemoryGraphEdge(fromId, targetId, "user_linked", 1.0), src);
		toasts.success($_("extraTools.mgCanvasEdgeCreated"));
		await loadEdges();
	}

	async function removeEdge(edgeId: string) {
		await call(commands.deleteMemoryGraphEdge(edgeId), src);
		await loadEdges();
	}

	async function saveEdit(node: MemoryNode, content: string, keywords: string[]) {
		await call(
			commands.editMemoryGraphNode({
				nodeId: node.id,
				expectedRev: node.rev,
				content,
				keywords,
				pinned: null,
				locked: null,
			}),
			src,
		);
		await onchanged();
	}

	async function togglePin(node: MemoryNode) {
		await call(commands.setMemoryGraphFlags(node.id, node.rev, !node.pinned, null), src);
		await onchanged();
	}

	async function toggleLock(node: MemoryNode) {
		await call(commands.setMemoryGraphFlags(node.id, node.rev, null, !node.locked), src);
		await onchanged();
	}

	async function setPromotion(node: MemoryNode, target: PromotionState) {
		await call(commands.setMemoryGraphPromotion(node.id, node.rev, target), src);
		await onchanged();
	}

	async function deleteNode(node: MemoryNode) {
		await call(commands.tombstoneMemoryGraphNode(node.id, node.rev), src);
		await onchanged();
		await loadEdges();
	}

	async function acceptProposal(id: string) {
		await call(commands.acceptMemoryGraphProposal(id), src);
		await onchanged();
		await loadEdges();
	}

	async function rejectProposal(id: string) {
		await call(commands.rejectMemoryGraphProposal(id), src);
		await onchanged();
	}

	async function rebuildIndex() {
		if (rebuilding) return;
		rebuilding = true;
		try {
			const count = await call(commands.rebuildMemoryGraphIndex(), src);
			toasts.success($_("extraTools.mgCanvasRebuildDone", { values: { count } }));
		} finally {
			rebuilding = false;
		}
	}

	function bandLabel(state: PromotionState): string {
		const map: Record<PromotionState, string> = {
			shared: $_("extraTools.mgPromoShared"),
			candidate: $_("extraTools.mgPromoCandidate"),
			local: $_("extraTools.mgPromoLocal"),
			demoted: $_("extraTools.mgPromoDemoted"),
		};
		return map[state];
	}

	function portal(node: HTMLElement) {
		document.body.appendChild(node);
		return { destroy: () => node.remove() };
	}
</script>

<svelte:window
	onpointermove={onPointerMove}
	onpointerup={onPointerUp}
	onkeydown={(e) => {
		if (e.key === "Escape") {
			if (connectingFromId) {
				connectingFromId = null;
				pointerWorld = null;
			} else {
				onclose();
			}
		}
	}}
/>

<div use:portal class="canvas-backdrop" role="dialog" aria-modal="true" aria-label={$_("extraTools.mgCanvasTitle")}>
	<header class="canvas-bar">
		<div class="bar-left">
			<h3>{$_("extraTools.mgCanvasTitle")}</h3>
			<span class="hint">{connectingFromId ? $_("extraTools.mgCanvasConnectingHint") : $_("extraTools.mgCanvasZoneHint")}</span>
		</div>
		<div class="bar-right">
			{#if dotMode}<Badge tone="warning">{$_("extraTools.mgCanvasLodDot")}</Badge>{/if}
			<span class="zoom-readout">{Math.round(cam.zoom * 100)}%</span>
			<IconButton
				size="sm"
				label={$_("extraTools.mgCanvasZoomOutAria")}
				onclick={() => (cam = zoomAtPoint(cam, 1 / 1.2, viewportW / 2, viewportH / 2))}
			>
				<ZoomOut />
			</IconButton>
			<IconButton
				size="sm"
				label={$_("extraTools.mgCanvasZoomInAria")}
				onclick={() => (cam = zoomAtPoint(cam, 1.2, viewportW / 2, viewportH / 2))}
			>
				<ZoomIn />
			</IconButton>
			<IconButton size="sm" label={$_("extraTools.mgCanvasFitAria")} onclick={fitAll}>
				<Maximize2 />
			</IconButton>
			<Button size="sm" variant="ghost" loading={rebuilding} onclick={rebuildIndex}>
				<RefreshCw size={14} />{$_("extraTools.mgCanvasRebuildBtn")}
			</Button>
			<IconButton size="sm" label={$_("extraTools.mgCanvasCloseAria")} onclick={onclose}>
				<X />
			</IconButton>
		</div>
	</header>

	<div
		class="stage"
		bind:this={stageEl}
		role="application"
		aria-label={$_("extraTools.mgCanvasTitle")}
		onwheel={onWheel}
		onpointerdown={startPan}
	>
		<div
			class="world"
			style:transform="translate({cam.panX}px, {cam.panY}px) scale({cam.zoom})"
		>
			<!-- 승격/강등 드롭 영역 배경 밴드 -->
			{#each PROMOTION_BANDS as band (band.state)}
				<div
					class="promo-band"
					data-zone={band.state}
					style:left="{band.xMin}px"
					style:width="{band.xMax - band.xMin}px"
				>
					<span class="band-title">{bandLabel(band.state)}</span>
				</div>
			{/each}

			<!-- SVG 엣지 레이어 -->
			<svg class="edge-layer" width="1" height="1" overflow="visible" aria-hidden="true">
				{#each visibleEdges as edge (edge.id)}
					{@const p1 = positions.get(edge.fromId)}
					{@const p2 = positions.get(edge.toId)}
					{#if p1 && p2}
						{@const c1 = cardCenter(p1)}
						{@const c2 = cardCenter(p2)}
						<path
							class="edge-path"
							data-kind={edge.kind}
							d={edgeBezierPath(c1, c2)}
						/>
					{/if}
				{/each}

				{#each ghostCards as g (g.proposal.id)}
					<path
						class="edge-path ghost-edge"
						d={edgeBezierPath(cardCenter(g.targetPos), cardCenter(g.pos))}
					/>
				{/each}

				{#if connectingFromId && pointerWorld}
					{@const startPos = positions.get(connectingFromId)}
					{#if startPos}
						<path
							class="edge-path preview-edge"
							d={edgeBezierPath(cardCenter(startPos), pointerWorld)}
						/>
					{/if}
				{/if}
			</svg>

			<!-- 사용자 엣지 삭제 핸들 (LOD 점 모드에서는 생략) -->
			{#if !dotMode}
				{#each visibleEdges as edge (edge.id)}
					{@const p1 = positions.get(edge.fromId)}
					{@const p2 = positions.get(edge.toId)}
					{#if p1 && p2}
						{@const c1 = cardCenter(p1)}
						{@const c2 = cardCenter(p2)}
						<button
							type="button"
							class="edge-del"
							aria-label={$_("extraTools.mgCanvasDeleteEdgeAria")}
							title={`${edge.kind}`}
							style:left="{(c1.x + c2.x) / 2 - 10}px"
							style:top="{(c1.y + c2.y) / 2 - 10}px"
							onpointerdown={(e) => e.stopPropagation()}
							onclick={() => removeEdge(edge.id)}
						>
							×
						</button>
					{/if}
				{/each}
			{/if}

			<!-- HTML 노드 레이어: LOD 점 모드 vs 뷰포트 컬링된 HTML 카드 -->
			{#if dotMode}
				{#each visibleNodes as node (node.id)}
					{@const pos = positions.get(node.id)}
					{#if pos}
						<button
							type="button"
							class="lod-dot"
							data-promo={node.promotion}
							class:pinned={node.pinned}
							style:left="{pos.x + CARD_WIDTH / 2 - 14}px"
							style:top="{pos.y + CARD_HEIGHT / 2 - 14}px"
							title={node.content}
							aria-label={node.content.slice(0, 60)}
							onpointerdown={(e) => e.stopPropagation()}
							onclick={() => {
								selectedId = node.id;
								cam = {
									zoom: 0.9,
									panX: viewportW / 2 - (pos.x + CARD_WIDTH / 2) * 0.9,
									panY: viewportH / 2 - (pos.y + CARD_HEIGHT / 2) * 0.9,
								};
							}}
						></button>
					{/if}
				{/each}
			{:else}
				{#each visibleNodes as node (node.id)}
					{@const pos = positions.get(node.id)}
					{#if pos}
						<MemoryNodeCard
							{node}
							x={pos.x}
							y={pos.y}
							selected={selectedId === node.id}
							connectingFrom={connectingFromId === node.id}
							connectTargetHighlight={connectingFromId !== null && connectingFromId !== node.id}
							onselect={() => (selectedId = node.id)}
							ondragstart={(e) => startCardDrag(node, e)}
							onstartconnect={() => {
								connectingFromId = node.id;
							}}
							oncompleteconnect={() => completeConnect(node.id)}
							onsaveedit={(content, keywords) => saveEdit(node, content, keywords)}
							ontogglepin={() => togglePin(node)}
							ontogglelock={() => toggleLock(node)}
							onpromote={(t) => setPromotion(node, t)}
							ondelete={() => deleteNode(node)}
							onopen={(cid, mid) => {
								onclose();
								onopen(cid, mid);
							}}
							onnudge={(dx, dy) => nudgeNode(node, dx, dy)}
						/>
					{/if}
				{/each}

				<!-- 잠긴 노드 대상 변경 제안 고스트 카드 -->
				{#each ghostCards as g (g.proposal.id)}
					<div
						class="ghost-card"
						style:left="{g.pos.x}px"
						style:top="{g.pos.y}px"
						style:width="{CARD_WIDTH}px"
						onpointerdown={(e) => e.stopPropagation()}
					>
						<div class="ghost-head">
							<Badge tone="warning">{$_("extraTools.mgCanvasGhostTitle")}</Badge>
							<span class="ghost-kind">{g.proposal.kind}</span>
						</div>
						<p class="ghost-text">{g.proposal.proposedContent}</p>
						<div class="ghost-acts">
							<Button size="sm" variant="primary" onclick={() => acceptProposal(g.proposal.id)}>
								<Check size={13} />{$_("extraTools.mgProposalAccept")}
							</Button>
							<Button size="sm" variant="ghost" onclick={() => rejectProposal(g.proposal.id)}>
								<X size={13} />{$_("extraTools.mgProposalReject")}
							</Button>
						</div>
					</div>
				{/each}
			{/if}
		</div>
	</div>
</div>

<style>
	.canvas-backdrop {
		position: fixed;
		inset: 0;
		z-index: 1100;
		display: flex;
		flex-direction: column;
		background: var(--bg);
		color: var(--text);
	}
	.canvas-bar {
		display: flex;
		align-items: center;
		justify-content: space-between;
		gap: var(--space-3);
		padding: 10px 16px;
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
		gap: 6px;
		flex-shrink: 0;
	}
	.zoom-readout {
		font-size: var(--text-xs);
		color: var(--text-muted);
		font-variant-numeric: tabular-nums;
		min-width: 40px;
		text-align: right;
	}
	.stage {
		position: relative;
		flex: 1;
		overflow: hidden;
		background-color: var(--bg-sunken);
		background-image: radial-gradient(color-mix(in oklab, var(--border-strong) 45%, transparent) 1px, transparent 1px);
		background-size: 24px 24px;
		cursor: grab;
		touch-action: none;
	}
	.stage:active {
		cursor: grabbing;
	}
	.world {
		position: absolute;
		left: 0;
		top: 0;
		transform-origin: 0 0;
		will-change: transform;
	}
	.promo-band {
		position: absolute;
		top: -1200px;
		height: 3600px;
		border-right: 1px dashed color-mix(in oklab, var(--border-strong) 55%, transparent);
		pointer-events: none;
	}
	.promo-band[data-zone="shared"] {
		background: color-mix(in oklab, var(--accent) 4%, transparent);
	}
	.promo-band[data-zone="candidate"] {
		background: color-mix(in oklab, var(--warning, #c98a1b) 4%, transparent);
	}
	.band-title {
		position: sticky;
		top: 16px;
		display: inline-block;
		margin: 1216px 0 0 18px;
		padding: 3px 10px;
		border-radius: 999px;
		background: var(--surface);
		border: 1px solid var(--border);
		font-size: var(--text-xs);
		font-weight: 600;
		color: var(--text-muted);
	}
	.edge-layer {
		position: absolute;
		left: 0;
		top: 0;
		pointer-events: none;
	}
	.edge-path {
		fill: none;
		stroke: var(--border-strong);
		stroke-width: 2;
	}
	.edge-path[data-kind="user_linked"] {
		stroke: var(--accent);
		stroke-width: 2.5;
	}
	.edge-path[data-kind="updates"] {
		stroke: var(--accent);
		stroke-dasharray: 6 4;
	}
	.edge-path[data-kind="contradicts"] {
		stroke: var(--danger, #d9534f);
		stroke-dasharray: 5 4;
	}
	.edge-path.ghost-edge {
		stroke: var(--warning, #c98a1b);
		stroke-dasharray: 4 4;
	}
	.edge-path.preview-edge {
		stroke: var(--accent);
		stroke-width: 2.5;
		stroke-dasharray: 6 4;
	}
	.edge-del {
		position: absolute;
		width: 20px;
		height: 20px;
		border-radius: 999px;
		border: 1px solid var(--border);
		background: var(--surface);
		color: var(--text-muted);
		font-size: 12px;
		line-height: 1;
		display: inline-flex;
		align-items: center;
		justify-content: center;
		cursor: pointer;
		opacity: 0.7;
	}
	.edge-del:hover {
		opacity: 1;
		color: var(--danger, #d9534f);
		border-color: var(--danger, #d9534f);
	}
	.lod-dot {
		position: absolute;
		width: 28px;
		height: 28px;
		border-radius: 999px;
		border: 2px solid var(--surface);
		background: var(--text-muted);
		cursor: pointer;
		box-shadow: var(--shadow-sm);
	}
	.lod-dot[data-promo="shared"] {
		background: var(--accent);
	}
	.lod-dot[data-promo="candidate"] {
		background: var(--warning, #c98a1b);
	}
	.lod-dot.pinned {
		box-shadow: 0 0 0 4px color-mix(in oklab, var(--accent) 45%, transparent);
	}
	.ghost-card {
		position: absolute;
		display: flex;
		flex-direction: column;
		gap: 8px;
		padding: 10px 12px;
		border-radius: var(--radius-md);
		border: 1.5px dashed var(--warning, #c98a1b);
		background: color-mix(in oklab, var(--surface) 82%, transparent);
		backdrop-filter: blur(4px);
		box-shadow: var(--shadow-sm);
	}
	.ghost-head {
		display: flex;
		align-items: center;
		justify-content: space-between;
		gap: 6px;
	}
	.ghost-kind {
		font-size: 10px;
		color: var(--text-muted);
	}
	.ghost-text {
		margin: 0;
		font-size: var(--text-xs);
		line-height: 1.45;
		color: var(--text);
	}
	.ghost-acts {
		display: flex;
		justify-content: flex-end;
		gap: 6px;
	}
</style>
