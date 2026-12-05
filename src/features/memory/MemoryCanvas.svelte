<script lang="ts">
	import { onMount } from "svelte";
	import { _ } from "svelte-i18n";
	// 메모리 캔버스 UI (5-P-5, 5-P-10, ADR-042):
	// - 독립 데이터 로드(목록 필터가 tombstoned여도 활성+대체 전체와 상대 shared 노드를 표시)
	// - 그래프 모드(기본: 자유 배치 + 드래그 시 상단 명시적 승격 독) / 보드 모드(칸반 레인, 금지 전이 사전 차단)
	// - 멀티터치 핀치 줌(PointerEvent 포인터 맵) + 모달 포커스 트랩/복원(Q6) + 100% tokens.css 변수
	import { Check, Columns3, Maximize2, Network, RefreshCw, X, ZoomIn, ZoomOut } from "@lucide/svelte";
	import type { MemoryEdge, MemoryNode, MemoryProposal, MemorySubjectType, PromotionState } from "$ipc/bindings";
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
		isPromotionTransitionAllowed,
		pinchCamera,
		PROMOTION_BANDS,
		promotionZoneAtX,
		resolveNodePositions,
		screenToWorld,
		zoomAtPoint,
		type CanvasCamera,
		type CanvasViewMode,
		type WorldPoint,
	} from "./canvasLayout";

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
	let closeBtnEl = $state<HTMLDivElement | null>(null);
	let stageEl = $state<HTMLDivElement | null>(null);
	let viewportW = $state(1000);
	let viewportH = $state(680);
	let cam = $state<CanvasCamera>({ panX: 520, panY: 72, zoom: 0.9 });
	let viewMode = $state<CanvasViewMode>("graph");
	let canvasNodes = $state<MemoryNode[]>([]);
	let edges = $state<MemoryEdge[]>([]);
	let selectedId = $state<string | null>(null);
	let connectingFromId = $state<string | null>(null);
	let pointerWorld = $state<WorldPoint | null>(null);
	let rebuilding = $state(false);
	let dockHover = $state<PromotionState | null>(null);

	// 드래그 중 임시 위치 오버라이드 (낙관적 부드러운 이동)
	let dragOverrides = $state<Record<string, WorldPoint>>({});
	let draggingNodeId = $state<string | null>(null);
	let dragOffsetWorld = $state<WorldPoint>({ x: 0, y: 0 });
	let panning = $state(false);
	let panStartScreen = $state<WorldPoint>({ x: 0, y: 0 });
	let panStartCam = $state<WorldPoint>({ x: 0, y: 0 });

	// Android 멀티터치 핀치 줌용 활성 포인터 맵
	const activePointers = new Map<number, WorldPoint>();
	let lastPinchDist = 0;

	const activeNodes = $derived(canvasNodes.filter((n) => n.lifecycle !== "tombstoned"));
	const draggingNode = $derived(draggingNodeId ? activeNodes.find((n) => n.id === draggingNodeId) ?? null : null);

	const positions = $derived.by(() => {
		const base = resolveNodePositions(activeNodes);
		for (const [id, pt] of Object.entries(dragOverrides)) {
			base.set(id, pt);
		}
		return base;
	});

	const bandBounds = $derived.by(() => {
		let minY = -400;
		let maxY = 1200;
		for (const p of positions.values()) {
			if (p.y - 320 < minY) minY = p.y - 320;
			if (p.y + CARD_HEIGHT + 480 > maxY) maxY = p.y + CARD_HEIGHT + 480;
		}
		return { top: minY, height: Math.max(1600, maxY - minY) };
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

	async function loadAll() {
		const [list, edgeList] = await Promise.all([
			call(commands.listMemoryGraphNodes(conversationId, null, null, null, null), { ...src, silent: true }).catch(() => [] as MemoryNode[]),
			call(commands.listMemoryGraphEdges(conversationId), { ...src, silent: true }).catch(() => [] as MemoryEdge[]),
		]);
		canvasNodes = list;
		edges = edgeList;
	}

	async function refreshBoth() {
		await Promise.all([loadAll(), onchanged()]);
	}

	function measureViewport() {
		if (!stageEl) return;
		const r = stageEl.getBoundingClientRect();
		viewportW = Math.max(300, r.width);
		viewportH = Math.max(240, r.height);
	}

	// 모달 포커스 진입 및 종료 시 복원 (Q6)
	onMount(() => {
		const prevFocus = document.activeElement instanceof HTMLElement ? document.activeElement : null;
		const firstFocusable = dialogEl?.querySelector<HTMLElement>("button, [href], input, select, textarea, [tabindex]:not([tabindex='-1'])");
		firstFocusable?.focus();
		return () => {
			prevFocus?.focus();
		};
	});

	$effect(() => {
		void conversationId;
		void loadAll();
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
		if (e.button !== 0 && e.pointerType === "mouse") return;
		activePointers.set(e.pointerId, { x: e.clientX, y: e.clientY });
		if (activePointers.size === 2) {
			panning = false;
			draggingNodeId = null;
			const pts = [...activePointers.values()];
			lastPinchDist = Math.hypot(pts[1].x - pts[0].x, pts[1].y - pts[0].y);
			return;
		}
		panning = true;
		panStartScreen = { x: e.clientX, y: e.clientY };
		panStartCam = { x: cam.panX, y: cam.panY };
		selectedId = null;
	}

	function startCardDrag(node: MemoryNode, e: PointerEvent) {
		if (!stageEl) return;
		activePointers.set(e.pointerId, { x: e.clientX, y: e.clientY });
		const r = stageEl.getBoundingClientRect();
		const w = screenToWorld(e.clientX - r.left, e.clientY - r.top, cam);
		const pos = positions.get(node.id) ?? { x: 0, y: 0 };
		draggingNodeId = node.id;
		dragOffsetWorld = { x: w.x - pos.x, y: w.y - pos.y };
		dockHover = null;
	}

	function detectDockZone(clientX: number, clientY: number): PromotionState | null {
		if (viewMode !== "graph" || !draggingNodeId) return null;
		const el = document.elementFromPoint(clientX, clientY);
		const zone = el?.closest<HTMLElement>("[data-dock-zone]")?.dataset.dockZone as PromotionState | undefined;
		return zone ?? null;
	}

	function onPointerMove(e: PointerEvent) {
		if (!stageEl) return;
		if (activePointers.has(e.pointerId)) {
			activePointers.set(e.pointerId, { x: e.clientX, y: e.clientY });
		}
		// 두 손가락 핀치 줌
		if (activePointers.size === 2) {
			const pts = [...activePointers.values()];
			const dist = Math.hypot(pts[1].x - pts[0].x, pts[1].y - pts[0].y);
			const r = stageEl.getBoundingClientRect();
			const midX = (pts[0].x + pts[1].x) / 2 - r.left;
			const midY = (pts[0].y + pts[1].y) / 2 - r.top;
			if (lastPinchDist > 0) {
				cam = pinchCamera(cam, lastPinchDist, dist, midX, midY);
			}
			lastPinchDist = dist;
			return;
		}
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
			dockHover = detectDockZone(e.clientX, e.clientY);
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

	async function onPointerUp(e: PointerEvent) {
		activePointers.delete(e.pointerId);
		if (activePointers.size < 2) lastPinchDist = 0;
		panning = false;
		if (!draggingNodeId) return;
		const id = draggingNodeId;
		draggingNodeId = null;
		const dropDock = dockHover ?? detectDockZone(e.clientX, e.clientY);
		dockHover = null;
		const finalPos = dragOverrides[id];
		if (!finalPos) return;
		const node = activeNodes.find((n) => n.id === id);
		try {
			if (viewMode === "graph") {
				// 그래프 모드: 자유 배치(위치만 저장) + 상단 독 위에 명시적으로 놓았을 때만 승격/강등 (5-P-10 5.1)
				if (dropDock && node && dropDock !== node.promotion && isPromotionTransitionAllowed(node.promotion, dropDock)) {
					await call(commands.setMemoryGraphPromotion(node.id, node.rev, dropDock), src);
				} else {
					await call(commands.updateMemoryGraphPosition(id, finalPos.x, finalPos.y), { ...src, silent: true });
				}
			} else {
				// 보드(레인) 모드: X좌표 열로 승격/강등하되 금지 전이(shared/demoted -> candidate)는 사전 차단
				await call(commands.updateMemoryGraphPosition(id, finalPos.x, finalPos.y), { ...src, silent: true });
				if (node) {
					const targetZone = promotionZoneAtX(finalPos.x + CARD_WIDTH / 2);
					if (targetZone !== node.promotion) {
						if (isPromotionTransitionAllowed(node.promotion, targetZone)) {
							await call(commands.setMemoryGraphPromotion(node.id, node.rev, targetZone), src);
						} else {
							toasts.info($_("extraTools.mgCanvasForbiddenTransition"));
						}
					}
				}
			}
			await refreshBoth();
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
		await refreshBoth();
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
		await loadAll();
	}

	async function removeEdge(edgeId: string) {
		await call(commands.deleteMemoryGraphEdge(edgeId), src);
		await loadAll();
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

	async function setPromotion(node: MemoryNode, target: PromotionState) {
		await call(commands.setMemoryGraphPromotion(node.id, node.rev, target), src);
		// 보드 모드에서 버튼으로 승격 상태를 바꿨을 때 해당 열의 X좌표도 함께 맞춰 다음 미세 드래그 시 되돌림 방지 (5-P-10 5.1)
		if (viewMode === "board") {
			const band = PROMOTION_BANDS.find((b) => b.state === target);
			const curPos = positions.get(node.id);
			if (band && curPos) {
				await call(commands.updateMemoryGraphPosition(node.id, band.columnX, curPos.y), { ...src, silent: true }).catch(() => {});
			}
		}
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
			if (connectingFromId) {
				connectingFromId = null;
				pointerWorld = null;
			} else {
				onclose();
			}
			return;
		}
		// 모달 포커스 트랩 (Q6)
		if (e.key === "Tab" && dialogEl) {
			const focusables = [...dialogEl.querySelectorAll<HTMLElement>("button:not([disabled]), [href], input:not([disabled]), select:not([disabled]), textarea:not([disabled]), [tabindex]:not([tabindex='-1'])")];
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

<svelte:window onpointermove={onPointerMove} onpointerup={onPointerUp} onpointercancel={onPointerUp} onkeydown={onKeydown} />

<div use:portal bind:this={dialogEl} class="canvas-backdrop" role="dialog" aria-modal="true" aria-label={$_("extraTools.mgCanvasTitle")}>
	<header class="canvas-bar">
		<div class="bar-left">
			<h3>{$_("extraTools.mgCanvasTitle")}</h3>
			<div class="mode-toggle" role="group" aria-label={$_("extraTools.mgCanvasModeAria")}>
				<Button size="sm" variant={viewMode === "graph" ? "primary" : "ghost"} onclick={() => (viewMode = "graph")}>
					{#snippet icon()}<Network size={13} />{/snippet}
					{$_("extraTools.mgCanvasModeGraph")}
				</Button>
				<Button size="sm" variant={viewMode === "board" ? "primary" : "ghost"} onclick={() => (viewMode = "board")}>
					{#snippet icon()}<Columns3 size={13} />{/snippet}
					{$_("extraTools.mgCanvasModeBoard")}
				</Button>
			</div>
			<span class="hint">
				{connectingFromId
					? $_("extraTools.mgCanvasConnectingHint")
					: viewMode === "graph"
						? $_("extraTools.mgCanvasGraphHint")
						: $_("extraTools.mgCanvasZoneHint")}
			</span>
		</div>
		<div class="bar-right" bind:this={closeBtnEl}>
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
				{#snippet icon()}<RefreshCw size={14} />{/snippet}
				{$_("extraTools.mgCanvasRebuildBtn")}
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
		<!-- 그래프 모드 드래그 중 상단 명시적 승격/강등 드롭 독 (5-P-10 5.1) -->
		{#if viewMode === "graph" && draggingNode}
			<div class="promo-dock" role="region" aria-label={$_("extraTools.mgCanvasDockAria")}>
				{#each (["shared", "local", "demoted"] as PromotionState[]) as zone (zone)}
					<div
						class="dock-slot"
						class:active={dockHover === zone}
						class:current={draggingNode.promotion === zone}
						data-dock-zone={zone}
					>
						{bandLabel(zone)}
					</div>
				{/each}
			</div>
		{/if}

		<div class="world" style:transform="translate({cam.panX}px, {cam.panY}px) scale({cam.zoom})">
			<!-- 보드 모드일 때만 승격/강등 레인 밴드 표시 -->
			{#if viewMode === "board"}
				{#each PROMOTION_BANDS as band (band.state)}
					<div
						class="promo-band"
						data-zone={band.state}
						style:left="{band.xMin}px"
						style:top="{bandBounds.top}px"
						style:width="{band.xMax - band.xMin}px"
						style:height="{bandBounds.height}px"
					>
						<span class="band-title" style:margin-top="{Math.max(16, -bandBounds.top + 16)}px">{bandLabel(band.state)}</span>
					</div>
				{/each}
			{/if}

			<!-- SVG 엣지 레이어 -->
			<svg class="edge-layer" width="1" height="1" overflow="visible" aria-hidden="true">
				{#each visibleEdges as edge (edge.id)}
					{@const p1 = positions.get(edge.fromId)}
					{@const p2 = positions.get(edge.toId)}
					{#if p1 && p2}
						{@const c1 = cardCenter(p1)}
						{@const c2 = cardCenter(p2)}
						<path class="edge-path" data-kind={edge.kind} d={edgeBezierPath(c1, c2)} />
					{/if}
				{/each}

				{#each ghostCards as g (g.proposal.id)}
					<path class="edge-path ghost-edge" d={edgeBezierPath(cardCenter(g.targetPos), cardCenter(g.pos))} />
				{/each}

				{#if connectingFromId && pointerWorld}
					{@const startPos = positions.get(connectingFromId)}
					{#if startPos}
						<path class="edge-path preview-edge" d={edgeBezierPath(cardCenter(startPos), pointerWorld)} />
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
							title={edge.kind}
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
							{conversationId}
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
							onsaveedit={(content, keywords, subjectType) => saveEdit(node, content, keywords, subjectType)}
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
					<!-- svelte-ignore a11y_no_static_element_interactions -->
					<div
						class="ghost-card"
						style:left="{g.pos.x}px"
						style:top="{g.pos.y}px"
						style:width="{CARD_WIDTH}px"
						onpointerdown={(e) => e.stopPropagation()}
					>
						<div class="ghost-head">
							<Badge tone="warning">{$_("extraTools.mgCanvasGhostTitle")}</Badge>
							<span class="ghost-kind">{proposalKindLabel(g.proposal.kind)}</span>
							{#if g.proposal.proposedSubjectType}
								<Badge>{subjectLabel(g.proposal.proposedSubjectType)}</Badge>
							{/if}
						</div>
						<p class="ghost-text">{g.proposal.proposedContent}</p>
						<div class="ghost-acts">
							<Button size="sm" variant="primary" onclick={() => acceptProposal(g.proposal.id)}>
								{#snippet icon()}<Check size={13} />{/snippet}
								{$_("extraTools.mgProposalAccept")}
							</Button>
							<Button size="sm" variant="ghost" onclick={() => rejectProposal(g.proposal.id)}>
								{#snippet icon()}<X size={13} />{/snippet}
								{$_("extraTools.mgProposalReject")}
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
		z-index: var(--z-viewer);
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
		padding: var(--space-2) var(--space-4);
		border-bottom: 1px solid var(--border);
		background: var(--surface);
		flex-shrink: 0;
		flex-wrap: wrap;
	}
	.bar-left {
		display: flex;
		align-items: center;
		gap: var(--space-3);
		min-width: 0;
	}
	.bar-left h3 {
		margin: 0;
		font-size: var(--text-md);
		white-space: nowrap;
	}
	.mode-toggle {
		display: inline-flex;
		gap: var(--space-1);
		padding: 2px;
		border-radius: var(--radius-sm);
		background: var(--bg-sunken);
		border: 1px solid var(--border);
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
	.promo-dock {
		position: absolute;
		top: var(--space-3);
		left: 50%;
		transform: translateX(-50%);
		z-index: var(--z-float);
		display: flex;
		gap: var(--space-2);
		padding: var(--space-2);
		border-radius: var(--radius-lg);
		border: 1px solid var(--border-strong);
		background: color-mix(in oklab, var(--surface) 88%, transparent);
		backdrop-filter: blur(8px);
		box-shadow: var(--shadow-md);
	}
	.dock-slot {
		padding: var(--space-2) var(--space-4);
		border-radius: var(--radius-md);
		border: 1.5px dashed var(--border-strong);
		font-size: var(--text-xs);
		font-weight: 600;
		color: var(--text-muted);
		transition: background var(--duration-fast) var(--ease), border-color var(--duration-fast) var(--ease), color var(--duration-fast) var(--ease);
	}
	.dock-slot.current {
		border-style: solid;
		opacity: 0.65;
	}
	.dock-slot.active {
		border-style: solid;
		border-color: var(--accent);
		background: var(--accent-soft);
		color: var(--accent-text);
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
		border-right: 1px dashed color-mix(in oklab, var(--border-strong) 55%, transparent);
		pointer-events: none;
	}
	.promo-band[data-zone="shared"] {
		background: color-mix(in oklab, var(--accent) 4%, transparent);
	}
	.promo-band[data-zone="candidate"] {
		background: color-mix(in oklab, var(--warning) 5%, transparent);
	}
	.band-title {
		position: sticky;
		top: var(--space-4);
		display: inline-block;
		margin-left: var(--space-4);
		padding: var(--space-1) var(--space-3);
		border-radius: var(--radius-full);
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
		stroke: var(--danger);
		stroke-dasharray: 5 4;
	}
	.edge-path.ghost-edge {
		stroke: var(--warning);
		stroke-dasharray: 4 4;
	}
	.edge-path.preview-edge {
		stroke: var(--accent);
		stroke-width: 2.5;
		stroke-dasharray: 6 4;
	}
	.edge-del {
		position: absolute;
		width: var(--space-5);
		height: var(--space-5);
		border-radius: var(--radius-full);
		border: 1px solid var(--border);
		background: var(--surface);
		color: var(--text-muted);
		font-size: var(--text-xs);
		line-height: 1;
		display: inline-flex;
		align-items: center;
		justify-content: center;
		cursor: pointer;
		opacity: 0.7;
	}
	.edge-del:hover {
		opacity: 1;
		color: var(--danger);
		border-color: var(--danger);
	}
	.lod-dot {
		position: absolute;
		width: var(--control-sm);
		height: var(--control-sm);
		border-radius: var(--radius-full);
		border: 2px solid var(--surface);
		background: var(--text-muted);
		cursor: pointer;
		box-shadow: var(--shadow-sm);
	}
	.lod-dot[data-promo="shared"] {
		background: var(--accent);
	}
	.lod-dot[data-promo="candidate"] {
		background: var(--warning);
	}
	.lod-dot.pinned {
		box-shadow: 0 0 0 4px color-mix(in oklab, var(--accent) 45%, transparent);
	}
	.ghost-card {
		position: absolute;
		display: flex;
		flex-direction: column;
		gap: var(--space-2);
		padding: var(--space-2) var(--space-3);
		border-radius: var(--radius-md);
		border: 1.5px dashed var(--warning);
		background: color-mix(in oklab, var(--surface) 84%, transparent);
		backdrop-filter: blur(4px);
		box-shadow: var(--shadow-sm);
	}
	.ghost-head {
		display: flex;
		align-items: center;
		justify-content: space-between;
		gap: var(--space-2);
	}
	.ghost-kind {
		font-size: var(--text-xs);
		color: var(--text-muted);
	}
	.ghost-text {
		margin: 0;
		font-size: var(--text-xs);
		line-height: var(--leading-tight);
		color: var(--text);
	}
	.ghost-acts {
		display: flex;
		justify-content: flex-end;
		gap: var(--space-2);
	}
</style>
