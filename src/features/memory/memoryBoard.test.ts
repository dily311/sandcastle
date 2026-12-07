import { describe, expect, it } from "vitest";
import type { MemoryNode, PromotionState } from "$ipc/bindings";
import { adjacentColumn, groupByPromotion, isPromotionTransitionAllowed } from "./boardLayout";

function makeNode(id: string, promotion: PromotionState, extra: Partial<MemoryNode> = {}): MemoryNode {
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
		canvasX: null,
		canvasY: null,
		originNodeId: null,
		...extra,
	};
}

describe("기억 보드 (칸반)", () => {
	it("승격 상태별 열로 나누고 지운 기억은 뺀다. 고정한 것 먼저, 그다음 최근 것 먼저", () => {
		const cols = groupByPromotion([
			makeNode("old", "local", { updatedAt: 1 }),
			makeNode("new", "local", { updatedAt: 5 }),
			makeNode("pin", "local", { updatedAt: 0, pinned: true }),
			makeNode("gone", "local", { lifecycle: "tombstoned" }),
			makeNode("s", "shared"),
		]);
		expect(cols.local.map((n) => n.id)).toEqual(["pin", "new", "old"]);
		expect(cols.shared.map((n) => n.id)).toEqual(["s"]);
		expect(cols.candidate).toEqual([]);
		expect(cols.demoted).toEqual([]);
	});

	it("공유·강등에서 후보로 바로 옮기는 것은 막는다", () => {
		expect(isPromotionTransitionAllowed("local", "candidate")).toBe(true);
		expect(isPromotionTransitionAllowed("shared", "candidate")).toBe(false);
		expect(isPromotionTransitionAllowed("demoted", "candidate")).toBe(false);
		expect(isPromotionTransitionAllowed("candidate", "shared")).toBe(true);
	});

	it("키보드 옆 열 이동은 막힌 열을 건너뛴다", () => {
		expect(adjacentColumn("local", -1)).toBe("candidate");
		expect(adjacentColumn("shared", 1)).toBe("local");
		expect(adjacentColumn("demoted", -1)).toBe("local");
		expect(adjacentColumn("shared", -1)).toBeNull();
		expect(adjacentColumn("demoted", 1)).toBeNull();
	});
});
