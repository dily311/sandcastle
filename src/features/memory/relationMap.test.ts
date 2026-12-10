import { describe, expect, it } from "vitest";
import type { Relation } from "$ipc/bindings";
import { dropped, edgeChange, layout, nodeOrder } from "./relationMap";

const r = (from: string, to: string, label = "x", tone = "neutral"): Relation => ({ from, to, label, tone });

describe("relationMap", () => {
	it("keeps previous node order and appends new names", () => {
		expect(nodeOrder([r("B", "C"), r("A", "B")], ["A", "B", "Z"])).toEqual(["A", "B", "C"]);
	});

	it("marks new, changed and dropped edges against the previous snapshot", () => {
		const prev = [r("A", "B", "friend"), r("B", "A", "rival")];
		expect(edgeChange(r("A", "B", "friend"), prev)).toBe("same");
		expect(edgeChange(r("A", "B", "lover"), prev)).toBe("changed");
		expect(edgeChange(r("A", "B", "friend", "positive"), prev)).toBe("changed");
		expect(edgeChange(r("A", "C"), prev)).toBe("new");
		expect(edgeChange(r("A", "C"), null)).toBe("same");
		expect(dropped([r("A", "B", "friend")], prev)).toEqual([r("B", "A", "rival")]);
	});

	it("curves two-way edges and keeps one-way edges straight", () => {
		const { nodes, edges } = layout([r("A", "B"), r("B", "A"), r("A", "C")], null, ["A", "B", "C"], { w: 400, h: 300, r: 18 });
		expect(nodes).toHaveLength(3);
		expect(edges[0].d).toContain("Q");
		expect(edges[1].d).toContain("Q");
		expect(edges[2].d).toContain("L");
		// 양방향 두 선의 말 자리가 겹치지 않음
		expect(Math.hypot(edges[0].lx - edges[1].lx, edges[0].ly - edges[1].ly)).toBeGreaterThan(10);
	});

	it("skips self edges and unknown names", () => {
		const { edges } = layout([r("A", "A"), r("A", "Q")], null, ["A"], { w: 200, h: 200, r: 10 });
		expect(edges).toEqual([]);
	});
});
