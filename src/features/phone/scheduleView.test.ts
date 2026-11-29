import { describe, expect, it } from "vitest";
import { bandOf, daysLabel, sortSlots } from "./scheduleView";

const names = { everyday: "매일", weekdays: "평일", weekend: "주말", day: (d: number) => "일월화수목금토"[d] };

describe("스케줄 글 (5-A-3)", () => {
	it("색 묶음은 백엔드와 같은 규칙", () => {
		expect([bandOf(100, false), bandOf(80, false), bandOf(79, false), bandOf(50, false), bandOf(49, false), bandOf(0, false), bandOf(60, true)]).toEqual([
			"busy",
			"busy",
			"medium",
			"medium",
			"free",
			"sleep",
			"sleep",
		]);
	});
	it("요일 묶음 이름, 그 밖은 월요일부터", () => {
		expect(daysLabel([0, 1, 2, 3, 4, 5, 6], names)).toBe("매일");
		expect(daysLabel([5, 4, 3, 2, 1], names)).toBe("평일");
		expect(daysLabel([6, 0], names)).toBe("주말");
		expect(daysLabel([0, 2, 4], names)).toBe("화·목·일");
	});
	it("시작 시각 순서", () => {
		const s = (start: string, days: number[]) => ({ days, start, end: "", activity: "", busy: 0, sleep: false });
		expect(sortSlots([s("19:00", [1]), s("09:00", [2]), s("09:00", [1])]).map((x) => `${x.start}/${x.days[0]}`)).toEqual(["09:00/1", "09:00/2", "19:00/1"]);
	});
});
