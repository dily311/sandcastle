import { expect, it } from "vitest";
import { ago, moment } from "./time";

it("가까운 때는 말로, 먼 때는 날짜로", () => {
	const now = new Date(2026, 11, 22, 10, 0).getTime();
	const at = (...x: [number, number, number, number, number]) => ago(new Date(...x).getTime(), "ko", now);
	expect(at(2026, 11, 22, 9, 40)).toBe("20분 전");
	expect(at(2026, 11, 22, 1, 0)).toBe("9시간 전");
	expect(at(2026, 11, 21, 20, 0)).toBe("어제");
	expect(at(2026, 9, 12, 8, 0)).toBe("10월 12일");
	expect(at(2025, 9, 12, 8, 0)).toBe("2025년 10월 12일");
	expect(ago(now + 5000, "ko", now)).toBe("방금");
});

it("사용자 날짜 형식은 오래된 날짜와 이야기 시각에 적용하고 상대 시간은 유지한다", () => {
	const now = new Date(2026, 11, 22, 10, 0).getTime();
	const at = new Date(2025, 0, 2, 8, 5).getTime();
	expect(ago(at, "ko", now, "YYYY-MM-DD")).toBe("2025-01-02");
	expect(ago(now - 20 * 60_000, "ko", now, "YYYY-MM-DD")).toBe("20분 전");
	expect(moment(at, "en", "M/D/YYYY")).toBe("1/2/2025 " + new Date(at).toLocaleTimeString("en", { timeStyle: "short" }));
	expect(ago(at, "ko", now, "YYYY년 M월 D일")).toBe("2025년 1월 2일");
	expect(ago(at, "ko", now, "MM/DD")).toBe("01/02");
	expect(ago(at, "ko", now, "YYYY-MM-QQ")).toBe(ago(at, "ko", now));
});