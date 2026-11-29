import { afterEach, describe, expect, it, vi } from "vitest";
import { fade, fly, reducedMotion } from "./motion";

function setReduced(on: boolean) {
	vi.stubGlobal("matchMedia", (q: string) => ({ matches: on && q.includes("reduce"), media: q, addEventListener() {}, removeEventListener() {} }));
}

describe("움직임 줄이기 (5-C-3-3)", () => {
	afterEach(() => vi.unstubAllGlobals());

	it("운영체제 설정이 켜져 있으면 전환 시간이 0", () => {
		setReduced(true);
		const el = document.createElement("div");
		expect(reducedMotion()).toBe(true);
		expect(fade(el, { duration: 180 }).duration).toBe(0);
		expect(fly(el, { x: -300, duration: 200 }).duration).toBe(0);
	});

	it("꺼져 있으면 준 시간 그대로", () => {
		setReduced(false);
		const el = document.createElement("div");
		expect(fade(el, { duration: 180 }).duration).toBe(180);
		expect(fly(el, { x: -300, duration: 200 }).duration).toBe(200);
	});
});
