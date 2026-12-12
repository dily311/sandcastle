import { describe, expect, it } from "vitest";
import type { MemoryNode, MemorySubjectType } from "$ipc/bindings";
import { adjacentColumn, entityLoreContent, groupByEntity, groupBySubject } from "./boardLayout";

function makeNode(id: string, subjectType: MemorySubjectType, extra: Partial<MemoryNode> = {}): MemoryNode {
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
		promotion: "local",
		sourceStale: false,
		type: "fact",
		subjectType,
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
	it("무엇에 대한 기억인지별 열로 나누고 지운 기억은 뺀다. 고정한 것 먼저, 그다음 최근 것 먼저", () => {
		const cols = groupBySubject([
			makeNode("old", "person", { updatedAt: 1 }),
			makeNode("new", "person", { updatedAt: 5 }),
			makeNode("pin", "person", { updatedAt: 0, pinned: true }),
			makeNode("gone", "person", { lifecycle: "tombstoned" }),
			makeNode("sword", "item"),
		]);
		expect(cols.person.map((n) => n.id)).toEqual(["pin", "new", "old"]);
		expect(cols.item.map((n) => n.id)).toEqual(["sword"]);
		expect(cols.event).toEqual([]);
		expect(cols.unknown).toEqual([]);
	});

	it("키보드 옆 열 이동은 끝에서 멈춘다", () => {
		expect(adjacentColumn("person", 1)).toBe("event");
		expect(adjacentColumn("event", -1)).toBe("person");
		expect(adjacentColumn("person", -1)).toBeNull();
		expect(adjacentColumn("unknown", 1)).toBeNull();
	});
});

describe("groupByEntity (M87)", () => {
	it("groups memories that share a keyword, skipping deleted ones and one-offs", () => {
		const nodes = [
			makeNode("a", "place", { keywords: ["오두막", "숲"], content: "오두막은 숲 가장자리에 있다", createdAt: 2 }),
			makeNode("b", "event", { keywords: [" 오두막 "], content: "오두막에서 불을 피웠다", createdAt: 1 }),
			makeNode("c", "item", { keywords: ["열쇠"], content: "은 열쇠" }),
			makeNode("d", "place", { keywords: ["오두막"], lifecycle: "tombstoned" }),
		];
		const out = groupByEntity(nodes);
		expect(out.map((e) => e.name)).toEqual(["오두막"]);
		expect(out[0].subject).toBe("place");
		expect(out[0].nodes.map((n) => n.id)).toEqual(["b", "a"]);
		expect(entityLoreContent(out[0])).toBe("- 오두막에서 불을 피웠다\n- 오두막은 숲 가장자리에 있다");
	});
	it("matches keywords case-insensitively and orders by size", () => {
		const nodes = [
			makeNode("a", "person", { keywords: ["Mina", "Rain"] }),
			makeNode("b", "person", { keywords: ["mina", "rain"] }),
			makeNode("c", "event", { keywords: ["MINA"] }),
		];
		expect(groupByEntity(nodes).map((e) => [e.name, e.nodes.length])).toEqual([
			["Mina", 3],
			["Rain", 2],
		]);
	});
});
