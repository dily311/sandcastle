import { describe, expect, it } from "vitest";
import type { MemoryEdge, MemoryNode, PromotionState } from "$ipc/bindings";
import {
	CARD_WIDTH,
	computeGhostPosition,
	cullVisibleEdges,
	cullVisibleNodes,
	edgeBezierPath,
	fitCameraToNodes,
	isDotLod,
	isPromotionTransitionAllowed,
	LOD_DOT_ZOOM,
	pinchCamera,
	promotionZoneAtX,
	resolveNodePositions,
	screenToWorld,
	worldToScreen,
	zoomAtPoint,
} from "./canvasLayout";

function makeNode(id: string, promotion: PromotionState, canvasX: number | null = null, canvasY: number | null = null): MemoryNode {
	return {
		id,
		characterId: "c1",
		personaId: "p1",
		conversationId: "conv1",
		gameSessionId: null,
		originScope: "chat",
		frame: "story",
		dedupeKey: null,
		lifecycle: "active",
		supersededBy: null,
		promotion,
		sourceStale: false,
		type: "fact",
		subjectType: "unknown",
		content: `기억 ${id}`,
		keywords: [],
		sourceRefs: [],
		createdSourceSeq: 1,
		importance: 0.6,
		confidenceLevel: "explicit",
		confidence: 0.85,
		reinforceCount: 0,
		validFromReal: 1,
		validUntilReal: null,
		validFromStory: null,
		validUntilStory: null,
		expiresAtReal: null,
		decay: 0.03,
		pinned: false,
		locked: false,
		origin: "auto",
		rev: 0,
		prevContent: null,
		createdAt: 1,
		updatedAt: 1,
		lastRecalledAt: null,
		recallCount: 0,
		canvasX,
		canvasY,
		originNodeId: null,
	};
}

describe("Memory Canvas 레이아웃·좌표·뷰포트 컬링·LOD (5-P-5)", () => {
	it("월드↔화면 좌표 변환이 가역적이고 커서 기준 줌이 월드 앵커를 고정한다", () => {
		const cam = { panX: 120, panY: -40, zoom: 0.8 };
		const s = worldToScreen(200, 150, cam);
		const w = screenToWorld(s.x, s.y, cam);
		expect(w.x).toBeCloseTo(200, 6);
		expect(w.y).toBeCloseTo(150, 6);

		const cursorX = 480;
		const cursorY = 300;
		const beforeAnchor = screenToWorld(cursorX, cursorY, cam);
		const zoomed = zoomAtPoint(cam, 1.5, cursorX, cursorY);
		const afterAnchor = screenToWorld(cursorX, cursorY, zoomed);
		expect(afterAnchor.x).toBeCloseTo(beforeAnchor.x, 5);
		expect(afterAnchor.y).toBeCloseTo(beforeAnchor.y, 5);
	});

	it("줌아웃 임계치(0.45) 미만에서는 경량 점(LOD dot) 모드로 전환된다", () => {
		expect(isDotLod(LOD_DOT_ZOOM - 0.01)).toBe(true);
		expect(isDotLod(LOD_DOT_ZOOM)).toBe(false);
		expect(isDotLod(1.0)).toBe(false);
	});

	it("저장된 canvasX/canvasY를 우선하고 없는 노드만 승격 영역 열에 자동 배치한다", () => {
		const nodes = [
			makeNode("n1", "shared", 999, 888),
			makeNode("n2", "shared", null, null),
			makeNode("n3", "local", null, null),
		];
		const pos = resolveNodePositions(nodes);
		expect(pos.get("n1")).toEqual({ x: 999, y: 888 });
		expect(pos.get("n2")!.x).toBeLessThan(pos.get("n3")!.x);
	});

	it("400개 노드에서도 뷰포트 컬링이 화면 밖 노드를 정확히 제외한다", () => {
		const nodes: MemoryNode[] = [];
		for (let i = 0; i < 400; i++) {
			const col = i % 20;
			const row = Math.floor(i / 20);
			nodes.push(makeNode(`n-${i}`, "local", col * 320, row * 220));
		}
		const pos = resolveNodePositions(nodes);
		const cam = { panX: 0, panY: 0, zoom: 1.0 };
		const visible = cullVisibleNodes(nodes, pos, cam, 900, 600, 50);
		expect(visible.length).toBeGreaterThan(0);
		expect(visible.length).toBeLessThan(30);

		const visibleIds = new Set(visible.map((n) => n.id));
		const edges: MemoryEdge[] = [
			{ id: "e1", fromId: "n-0", toId: "n-1", kind: "user_linked", weight: 1, origin: "user", createdAt: 1, updatedAt: 1 },
			{ id: "e2", fromId: "n-398", toId: "n-399", kind: "related", weight: 0.5, origin: "auto", createdAt: 1, updatedAt: 1 },
		];
		const visEdges = cullVisibleEdges(edges, visibleIds);
		expect(visEdges.map((e) => e.id)).toEqual(["e1"]);
	});

	it("드롭 X 좌표로 승격 영역을 정확히 판정하고 고스트 노드·베지어·Fit 카메라를 계산한다", () => {
		expect(promotionZoneAtX(-500)).toBe("shared");
		expect(promotionZoneAtX(-120)).toBe("candidate");
		expect(promotionZoneAtX(180)).toBe("local");
		expect(promotionZoneAtX(520)).toBe("demoted");

		const ghost = computeGhostPosition({ x: 100, y: 200 }, 1);
		expect(ghost.x).toBeGreaterThan(100 + CARD_WIDTH);
		expect(ghost.y).toBeGreaterThan(200);

		const d = edgeBezierPath({ x: 0, y: 0 }, { x: 200, y: 100 });
		expect(d.startsWith("M 0 0 C")).toBe(true);

		const pos = resolveNodePositions([makeNode("a", "shared"), makeNode("b", "demoted")]);
		const fit = fitCameraToNodes(pos, 1200, 800);
		expect(fit.zoom).toBeGreaterThan(0.2);
		expect(fit.zoom).toBeLessThanOrEqual(1.0);
	});

	it("금지 승격 전이(shared/demoted -> candidate)를 차단하고 두 손가락 핀치 줌을 계산한다 (5-P-10)", () => {
		expect(isPromotionTransitionAllowed("local", "candidate")).toBe(true);
		expect(isPromotionTransitionAllowed("shared", "candidate")).toBe(false);
		expect(isPromotionTransitionAllowed("demoted", "candidate")).toBe(false);
		expect(isPromotionTransitionAllowed("shared", "local")).toBe(true);
		expect(isPromotionTransitionAllowed("demoted", "shared")).toBe(true);

		const base = { panX: 100, panY: 100, zoom: 1.0 };
		const zoomedIn = pinchCamera(base, 100, 150, 300, 200);
		expect(zoomedIn.zoom).toBeCloseTo(1.5, 4);
		const ignored = pinchCamera(base, 4, 150, 300, 200);
		expect(ignored).toEqual(base);
	});
});
