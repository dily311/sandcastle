import { describe, expect, it } from "vitest";
import { layoutLocations, neighborInDirection } from "./layout";

const loc = (id: string, settings?: unknown) => ({ id, settings });

describe("RPG 타일 배치 (4-C-2-1)", () => {
	it("시작 장소에서 길을 따라 걸음 수가 열, 같은 걸음 안의 순서가 행", () => {
		const m = layoutLocations([loc("a"), loc("b"), loc("c"), loc("d")], [
			{ fromId: "a", toId: "b" },
			{ fromId: "a", toId: "c" },
			{ fromId: "b", toId: "d" },
		], "a");
		expect(m.get("a")).toEqual({ x: 0, y: 0 });
		expect(m.get("b")).toEqual({ x: 1, y: 0 });
		expect(m.get("c")).toEqual({ x: 1, y: 1 });
		expect(m.get("d")).toEqual({ x: 2, y: 0 });
	});

	it("제작자가 적은 칸 좌표를 먼저 쓰고, 겹치지 않게 비켜 놓는다", () => {
		const m = layoutLocations([loc("a"), loc("b", { mapPos: { x: 1, y: 0 } }), loc("c")], [
			{ fromId: "a", toId: "c" },
		], "a");
		expect(m.get("b")).toEqual({ x: 1, y: 0 });
		expect(m.get("c")).toEqual({ x: 1, y: 1 }); // (1,0)은 b가 차지
	});

	it("이어지지 않은 장소는 옆에 따로, 모든 장소가 칸을 받는다", () => {
		const m = layoutLocations([loc("a"), loc("b"), loc("x")], [{ fromId: "a", toId: "b" }], "a");
		expect(m.size).toBe(3);
		expect(m.get("x")!.x).toBeGreaterThan(m.get("b")!.x);
		const cells = [...m.values()].map((c) => `${c.x},${c.y}`);
		expect(new Set(cells).size).toBe(cells.length);
	});

	it("목록에 없는 장소로 가는 길은 무시", () => {
		const m = layoutLocations([loc("a")], [{ fromId: "a", toId: "ghost" }], "a");
		expect([...m.keys()]).toEqual(["a"]);
	});
});

describe("방향키 이동 (4-C-2-3)", () => {
	const cells = new Map([
		["a", { x: 0, y: 0 }],
		["b", { x: 1, y: 0 }],
		["c", { x: 1, y: 1 }],
		["d", { x: 0, y: 2 }],
	]);
	it("그 방향의 갈 수 있는 곳 중 곧게 놓인 가까운 곳", () => {
		expect(neighborInDirection(cells, "a", ["b", "c", "d"], "right")).toBe("b");
		expect(neighborInDirection(cells, "a", ["c", "d"], "down")).toBe("d"); // 곧게 아래인 d가 비스듬한 c보다 먼저
		expect(neighborInDirection(cells, "a", ["c"], "down")).toBe("c");
		expect(neighborInDirection(cells, "a", ["c", "d"], "right")).toBe("c");
	});
	it("그 방향에 갈 곳이 없거나 지금 칸을 모르면 null", () => {
		expect(neighborInDirection(cells, "a", ["b", "c"], "left")).toBeNull();
		expect(neighborInDirection(cells, "a", ["b"], "up")).toBeNull();
		expect(neighborInDirection(cells, "nowhere", ["b"], "right")).toBeNull();
	});
});
