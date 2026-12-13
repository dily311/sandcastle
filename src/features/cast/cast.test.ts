import { describe, expect, it } from "vitest";
import { castSummary, isValidName } from "./cast.svelte";

const t = (key: string, opts?: { values?: Record<string, string> }) =>
	`${key}${opts?.values ? JSON.stringify(opts.values) : ""}`;
const m = (p: Partial<{ alwaysActive: boolean; keys: string[]; name: string; description: string }>) => ({
	alwaysActive: false,
	keys: [],
	name: "유나",
	description: "동생",
	...p,
});

describe("다인봇 출연진", () => {
	it("이름은 말머리 형식을 깨는 문자를 못 씀", () => {
		expect(isValidName("유나")).toBe(true);
		expect(isValidName("  ")).toBe(false);
		expect(isValidName("a|b")).toBe(false);
		expect(isValidName("a:b")).toBe(false);
		expect(isValidName("<b>")).toBe(false);
	});
	it("요약: 설명 없음 → 상시 → 키워드 → 이름", () => {
		expect(castSummary(m({ description: " " }), t)).toBe("cast.summaryNoDesc");
		expect(castSummary(m({ alwaysActive: true }), t)).toBe("cast.summaryAlways");
		expect(castSummary(m({ keys: ["유", "Yuna"] }), t)).toBe("유 · Yuna");
		expect(castSummary(m({}), t)).toBe('cast.summaryByName{"name":"유나"}');
	});
});
