import { describe, expect, it } from "vitest";
import { edgeOf, swipeOf } from "./gesture";

describe("쓸기 판별 (5-C-4-1)", () => {
	it("옆으로 충분히, 세로로는 조금만 움직였을 때만", () => {
		expect(swipeOf({ x: 10, y: 100 }, { x: 90, y: 110 })).toBe("right");
		expect(swipeOf({ x: 300, y: 100 }, { x: 220, y: 90 })).toBe("left");
		expect(swipeOf({ x: 10, y: 100 }, { x: 50, y: 100 })).toBeNull(); // 덜 감
		expect(swipeOf({ x: 10, y: 100 }, { x: 120, y: 200 })).toBeNull(); // 세로 스크롤
	});
	it("가장자리에서 시작했는지", () => {
		expect(edgeOf(5, 400)).toBe("left");
		expect(edgeOf(390, 400)).toBe("right");
		expect(edgeOf(200, 400)).toBeNull();
	});
});
