import { describe, expect, it } from "vitest";
import type { ConcreteKind } from "./model";
import { spawn, step } from "./sim";

const b = { w: 800, h: 600 };
function seeded(seed = 7) {
	let s = seed;
	return () => ((s = (s * 16807) % 2147483647) - 1) / 2147483646;
}
const KINDS: ConcreteKind[] = ["rain", "snow", "petals", "leaves", "fireflies", "meteors"];

describe("파티클 움직임", () => {
	it("오래 돌려도 값이 깨지지 않고 화면 근처에 머묾", () => {
		for (const kind of KINDS) {
			const r = seeded();
			let p = spawn(kind, b, r);
			for (let i = 0; i < 6000; i++) {
				p = step(kind, p, 1 / 60, b, r);
				expect(Number.isFinite(p.x) && Number.isFinite(p.y) && Number.isFinite(p.alpha)).toBe(true);
				expect(p.alpha).toBeGreaterThanOrEqual(0);
				expect(p.alpha).toBeLessThanOrEqual(1);
				expect(p.y).toBeLessThan(b.h + 200);
			}
		}
	});

	it("긴 정지 뒤에도 한 번에 튀지 않음 (dt 상한)", () => {
		const r = seeded();
		const p = spawn("snow", b, r);
		const y0 = p.y;
		const q = step("snow", { ...p, y: y0 }, 60, b, r);
		expect(Math.abs(q.y - y0)).toBeLessThan(10);
	});

	it("바닥을 지난 눈은 위에서 다시 시작", () => {
		const r = seeded();
		const p = { ...spawn("snow", b, r), y: b.h + 31 };
		expect(step("snow", p, 1 / 60, b, r).y).toBeLessThan(0);
	});
});
