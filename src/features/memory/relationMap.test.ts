import { describe, expect, it } from "vitest";
import type { Relation } from "$ipc/bindings";
import { boardLayout, byPerson, centerName, dropped, edgeChange, nodeOrder } from "./relationMap";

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

	it("curves two-way edges, keeps one-way edges straight and skips self edges or unknown names", () => {
		const { nodes, edges } = boardLayout([r("A", "B"), r("B", "A"), r("A", "C"), r("A", "A"), r("A", "Q")], null, ["A", "B", "C"], { w: 400, h: 300, r: 18 }, null);
		expect(nodes).toHaveLength(3);
		expect(edges.map((e) => e.d.includes("Q"))).toEqual([true, true, false]);
	});
});

describe("relation board (M93)", () => {
	const rels = [r("유나", "민수", "믿기 시작함"), r("민수", "유나", "고마움"), r("아리아", "유나", "오랜 동료"), r("아리아", "민수", "경계")];
	const order = nodeOrder(rels);

	it("puts the most connected person in the middle", () => {
		expect(centerName(rels, order)).toBe("유나");
		const { nodes } = boardLayout(rels, null, order, { w: 800, h: 600, r: 40 }, "유나");
		expect(nodes[0].x).toBe(400);
		expect(nodes).toHaveLength(3);
	});

	it("bends two-way arrows apart so their labels do not overlap", () => {
		const { edges } = boardLayout(rels, null, order, { w: 800, h: 600, r: 40 }, "유나");
		const ab = edges.find((e) => e.rel.from === "유나" && e.rel.to === "민수")!;
		const ba = edges.find((e) => e.rel.from === "민수" && e.rel.to === "유나")!;
		expect(Math.hypot(ab.lx - ba.lx, ab.ly - ba.ly)).toBeGreaterThanOrEqual(50);
	});

	it("bends a straight arrow around a person standing in its way", () => {
		// 가운데 C, 둘레 위·오른쪽·아래·왼쪽 — 위(A)에서 아래(B)로 가는 곧은 선은 C를 지남
		const five = [r("C", "A"), r("C", "D"), r("C", "B"), r("C", "E"), r("A", "B")];
		const { nodes, edges } = boardLayout(five, null, ["C", "A", "D", "B", "E"], { w: 800, h: 600, r: 40 }, "C");
		const e = edges.find((x) => x.rel.from === "A" && x.rel.to === "B")!;
		expect(e.d).toContain("Q");
		const mid = nodes[0];
		expect(Math.hypot(e.lx - mid.x, e.ly - mid.y)).toBeGreaterThan(60);
	});

	it("lists for each person how they see others and how others see them", () => {
		const p = byPerson(rels, order).find((x) => x.name === "민수")!;
		expect(p.sees.map((x) => x.label)).toEqual(["고마움"]);
		expect(p.seenBy.map((x) => x.label)).toEqual(["믿기 시작함", "경계"]);
	});
});
