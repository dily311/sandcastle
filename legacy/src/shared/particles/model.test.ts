import { describe, expect, it } from "vitest";
import type { ParticleSetting_Serialize as ParticleSetting } from "$ipc/bindings";
import { MAX_PARTICLES, MOBILE_FACTOR, choiceFor, plan, seasonKind } from "./model";

const env = { now: new Date(2026, 3, 10), mobile: false, reducedMotion: false };

describe("파티클 계획", () => {
	it("기본은 끔, 움직임 줄이기면 켜져 있어도 끔", () => {
		expect(plan({ kind: "off", intensity: "normal" }, env)).toBeNull();
		expect(plan({ kind: "rain", intensity: "heavy" }, { ...env, reducedMotion: true })).toBeNull();
	});

	it("세기가 셀수록 많고, 모든 종류가 상한 안", () => {
		for (const kind of ["rain", "snow", "petals", "leaves", "fireflies", "meteors"] as const) {
			const l = plan({ kind, intensity: "light" }, env)!.count;
			const n = plan({ kind, intensity: "normal" }, env)!.count;
			const h = plan({ kind, intensity: "heavy" }, env)!.count;
			expect(l).toBeLessThan(n);
			expect(n).toBeLessThan(h);
			expect(h).toBeLessThanOrEqual(MAX_PARTICLES);
		}
	});

	it("Android는 개수를 낮춤", () => {
		const pc = plan({ kind: "snow", intensity: "normal" }, env)!.count;
		const mobile = plan({ kind: "snow", intensity: "normal" }, { ...env, mobile: true })!.count;
		expect(mobile).toBe(Math.round(pc * MOBILE_FACTOR));
	});

	it("계절 자동 모드는 날짜만 봄", () => {
		expect(seasonKind(new Date(2026, 3, 1))).toBe("petals");
		expect(seasonKind(new Date(2026, 5, 1))).toBe("fireflies");
		expect(seasonKind(new Date(2026, 7, 1))).toBe("rain");
		expect(seasonKind(new Date(2026, 9, 1))).toBe("leaves");
		expect(seasonKind(new Date(2026, 11, 12))).toBe("snow");
		expect(seasonKind(new Date(2027, 0, 5))).toBe("snow");
		expect(plan({ kind: "season", intensity: "normal" }, { ...env, now: new Date(2026, 11, 12) })!.kind).toBe("snow");
	});

	it("캐릭터별 값이 기본값을 덮음", () => {
		const s: ParticleSetting = {
			default: { kind: "snow", intensity: "light" },
			byCharacter: { c1: { kind: "meteors", intensity: "heavy" } },
		};
		expect(choiceFor(s, "c1").kind).toBe("meteors");
		expect(choiceFor(s, "c2").kind).toBe("snow");
		expect(choiceFor(s, null).kind).toBe("snow");
		expect(choiceFor(undefined, "c1").kind).toBe("off");
	});
});
