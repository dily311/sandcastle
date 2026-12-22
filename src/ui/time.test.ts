import { expect, it } from "vitest";
import { ago } from "./time";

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
