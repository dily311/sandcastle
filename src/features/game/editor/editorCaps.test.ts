import { describe, expect, it } from "vitest";
import { effectiveCaps, tabShown } from "./editorCaps";

describe("편집기 기능 (4-B-1)", () => {
	it("템플릿이 허용하고 게임이 끄지 않은 것만 켜짐", () => {
		const c = effectiveCaps({ map: false, time: true }, { time: false });
		expect(c.map).toBe(false);
		expect(c.time).toBe(false);
		expect(c.location).toBe(true);
		expect(effectiveCaps(null, null).inventory).toBe(true);
	});
	it("꺼진 기능만 쓰는 탭은 숨김", () => {
		const c = effectiveCaps({}, { location: false, time: false });
		expect(tabShown("maps", c)).toBe(false);
		expect(tabShown("time", c)).toBe(false);
		expect(tabShown("weather", c)).toBe(false);
		expect(tabShown("scenes", c)).toBe(true);
		expect(tabShown("maps", effectiveCaps({}, {}))).toBe(true);
		expect(tabShown("items", c)).toBe(true);
		expect(tabShown("items", effectiveCaps({}, { inventory: false }))).toBe(false);
	});
});
