import type { MemoryEdge, MemoryNode, PromotionState } from "$ipc/bindings";

export type CanvasViewMode = "graph" | "board";

export interface CanvasCamera {
	panX: number;
	panY: number;
	zoom: number;
}

export interface WorldPoint {
	x: number;
	y: number;
}

export interface PromotionBand {
	state: PromotionState;
	xMin: number;
	xMax: number;
	columnX: number;
}

export const CARD_WIDTH = 256;
export const CARD_HEIGHT = 154;
export const CARD_GAP_Y = 26;
export const LOD_DOT_ZOOM = 0.45;
export const MIN_ZOOM = 0.2;
export const MAX_ZOOM = 2.0;

/**
 * 승격 영역 밴드 (월드 좌표 기준):
 * 카드를 원하는 열(Shared / Candidate / Local / Demoted)로 드래그해 놓으면 즉시 승격/강등 전이가 일어난다.
 */
export const PROMOTION_BANDS: readonly PromotionBand[] = [
	{ state: "shared", xMin: -680, xMax: -340, columnX: -620 },
	{ state: "candidate", xMin: -340, xMax: 0, columnX: -280 },
	{ state: "local", xMin: 0, xMax: 360, columnX: 60 },
	{ state: "demoted", xMin: 360, xMax: 720, columnX: 420 },
] as const;

export function clampZoom(zoom: number): number {
	return Math.max(MIN_ZOOM, Math.min(MAX_ZOOM, zoom));
}

export function isDotLod(zoom: number): boolean {
	return zoom < LOD_DOT_ZOOM;
}

export function worldToScreen(wx: number, wy: number, cam: CanvasCamera): WorldPoint {
	return {
		x: wx * cam.zoom + cam.panX,
		y: wy * cam.zoom + cam.panY,
	};
}

export function screenToWorld(sx: number, sy: number, cam: CanvasCamera): WorldPoint {
	return {
		x: (sx - cam.panX) / cam.zoom,
		y: (sy - cam.panY) / cam.zoom,
	};
}

/** 커서(screenX, screenY) 아래 월드 좌표를 고정한 채 확대/축소 */
export function zoomAtPoint(cam: CanvasCamera, factor: number, screenX: number, screenY: number): CanvasCamera {
	const nextZoom = clampZoom(cam.zoom * factor);
	const anchor = screenToWorld(screenX, screenY, cam);
	return {
		zoom: nextZoom,
		panX: screenX - anchor.x * nextZoom,
		panY: screenY - anchor.y * nextZoom,
	};
}

/** 드롭된 카드 중심 X 좌표로 승격/강등 영역 판정 (보드 모드 전용) */
export function promotionZoneAtX(centerWorldX: number): PromotionState {
	if (centerWorldX < -340) return "shared";
	if (centerWorldX < 0) return "candidate";
	if (centerWorldX < 360) return "local";
	return "demoted";
}

/** 백엔드 상태 머신과 동일한 승격 전이 허용 여부 (shared/demoted -> candidate 금지) */
export function isPromotionTransitionAllowed(from: PromotionState, to: PromotionState): boolean {
	if (from === to) return true;
	if (to === "candidate") return from === "local";
	return true;
}

/** 두 손가락 핀치 줌 카메라 계산 (Android/터치 지원) */
export function pinchCamera(cam: CanvasCamera, prevDist: number, nextDist: number, midX: number, midY: number): CanvasCamera {
	if (!Number.isFinite(prevDist) || !Number.isFinite(nextDist) || prevDist < 8 || nextDist < 8) {
		return cam;
	}
	const factor = Math.max(0.5, Math.min(2.0, nextDist / prevDist));
	return zoomAtPoint(cam, factor, midX, midY);
}

/** 저장된 월드 좌표가 있으면 그대로 쓰고, 없으면 승격 영역 열 안에 결정적 자동 배치 */
export function resolveNodePositions(nodes: readonly MemoryNode[]): Map<string, WorldPoint> {
	const counts: Record<PromotionState, number> = {
		shared: 0,
		candidate: 0,
		local: 0,
		demoted: 0,
	};
	const map = new Map<string, WorldPoint>();
	for (const n of nodes) {
		if (n.canvasX != null && n.canvasY != null && Number.isFinite(n.canvasX) && Number.isFinite(n.canvasY)) {
			map.set(n.id, { x: n.canvasX, y: n.canvasY });
			continue;
		}
		const band = PROMOTION_BANDS.find((b) => b.state === n.promotion) ?? PROMOTION_BANDS[2];
		const idx = counts[n.promotion];
		counts[n.promotion] = idx + 1;
		map.set(n.id, {
			x: band.columnX,
			y: 64 + idx * (CARD_HEIGHT + CARD_GAP_Y),
		});
	}
	return map;
}

/** 뷰포트 컬링: 화면(+여유 margin)과 겹치는 노드만 렌더링 대상으로 남긴다 */
export function cullVisibleNodes(
	nodes: readonly MemoryNode[],
	positions: ReadonlyMap<string, WorldPoint>,
	cam: CanvasCamera,
	viewportW: number,
	viewportH: number,
	marginPx = 160,
): MemoryNode[] {
	if (viewportW <= 0 || viewportH <= 0) return [...nodes];
	const topLeft = screenToWorld(-marginPx, -marginPx, cam);
	const botRight = screenToWorld(viewportW + marginPx, viewportH + marginPx, cam);
	const out: MemoryNode[] = [];
	for (const n of nodes) {
		const p = positions.get(n.id);
		if (!p) continue;
		const x2 = p.x + CARD_WIDTH;
		const y2 = p.y + CARD_HEIGHT;
		if (x2 >= topLeft.x && p.x <= botRight.x && y2 >= topLeft.y && p.y <= botRight.y) {
			out.push(n);
		}
	}
	return out;
}

/** 보이는 노드 집합과 연결된 엣지만 유지 */
export function cullVisibleEdges(edges: readonly MemoryEdge[], visibleIds: ReadonlySet<string>): MemoryEdge[] {
	return edges.filter((e) => visibleIds.has(e.fromId) || visibleIds.has(e.toId));
}

/** 잠긴 노드 대상 고스트 제안 카드의 월드 좌표 (대상 노드 오른쪽에 나란히 배치) */
export function computeGhostPosition(targetPos: WorldPoint, offsetIndex: number): WorldPoint {
	return {
		x: targetPos.x + CARD_WIDTH + 54,
		y: targetPos.y + offsetIndex * (CARD_HEIGHT + 18),
	};
}

/** 두 카드 중심 사이 부드러운 3차 베지어 SVG 경로 문자열 */
export function edgeBezierPath(a: WorldPoint, b: WorldPoint): string {
	const dx = b.x - a.x;
	const c = Math.max(48, Math.min(220, Math.abs(dx) * 0.45));
	const c1x = a.x + (dx >= 0 ? c : -c);
	const c2x = b.x - (dx >= 0 ? c : -c);
	return `M ${a.x} ${a.y} C ${c1x} ${a.y}, ${c2x} ${b.y}, ${b.x} ${b.y}`;
}

export function cardCenter(pos: WorldPoint): WorldPoint {
	return { x: pos.x + CARD_WIDTH / 2, y: pos.y + CARD_HEIGHT / 2 };
}

/** 모든 노드가 한눈에 들어오도록 카메라 맞춤 */
export function fitCameraToNodes(
	positions: ReadonlyMap<string, WorldPoint>,
	viewportW: number,
	viewportH: number,
): CanvasCamera {
	if (positions.size === 0 || viewportW <= 0 || viewportH <= 0) {
		return { panX: viewportW / 2, panY: 80, zoom: 0.9 };
	}
	let minX = Number.POSITIVE_INFINITY;
	let minY = Number.POSITIVE_INFINITY;
	let maxX = Number.NEGATIVE_INFINITY;
	let maxY = Number.NEGATIVE_INFINITY;
	for (const p of positions.values()) {
		minX = Math.min(minX, p.x);
		minY = Math.min(minY, p.y);
		maxX = Math.max(maxX, p.x + CARD_WIDTH);
		maxY = Math.max(maxY, p.y + CARD_HEIGHT);
	}
	const pad = 80;
	const contentW = Math.max(CARD_WIDTH, maxX - minX);
	const contentH = Math.max(CARD_HEIGHT, maxY - minY);
	const zoom = clampZoom(Math.min((viewportW - pad * 2) / contentW, (viewportH - pad * 2) / contentH, 1.0));
	const cx = (minX + maxX) / 2;
	const cy = (minY + maxY) / 2;
	return {
		zoom,
		panX: viewportW / 2 - cx * zoom,
		panY: viewportH / 2 - cy * zoom,
	};
}
