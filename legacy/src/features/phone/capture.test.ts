import { describe, expect, it } from "vitest";
import { selectCaptureRange } from "./capture";

describe("폰 말풍선 캡처", () => {
	const lines = ["a:0", "a:1", "a:2", "b:0", "b:1"];
	const tap = (id: string, picked = new Set<string>()) => selectCaptureRange(lines, picked, id);

	it("한 말풍선만 선택하거나 다시 눌러 해제한다", () => {
		const single = tap("a:1");
		expect([...single]).toEqual(["a:1"]);
		expect(tap("a:1", single).size).toBe(0);
	});
	it("한 메시지 중간부터 다음 메시지 첫 줄까지 양방향으로 선택한다", () => {
		const expected = ["a:1", "a:2", "b:0"];
		expect([...tap("b:0", tap("a:1"))]).toEqual(expected);
		expect([...tap("a:1", tap("b:0"))]).toEqual(expected);
	});
	it("범위가 완성되거나 시작 줄이 사라지면 새 선택을 시작한다", () => {
		expect([...tap("a:2", tap("b:1", tap("a:0")))]).toEqual(["a:2"]);
		expect([...tap("a:2", new Set(["removed"]))]).toEqual(["a:2"]);
	});
});
