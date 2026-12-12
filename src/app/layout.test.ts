import { afterEach, describe, expect, it, vi } from "vitest";

// 좁은 배치(narrow) 판정: 데스크톱은 창 폭만, 휴대폰은 가로로 돌려 높이가 낮아도 좁은 배치
let os = "windows";
vi.mock("@tauri-apps/plugin-os", () => ({ platform: () => os }));

async function load(platform: string, size: { width: number; height: number }) {
	os = platform;
	vi.stubGlobal("matchMedia", (q: string) => {
		const w = /max-width: (\d+)px/.exec(q);
		const h = /max-height: (\d+)px/.exec(q);
		const matches = w ? size.width <= Number(w[1]) : h ? size.height <= Number(h[1]) : false;
		return { matches, media: q, addEventListener: () => {}, removeEventListener: () => {} };
	});
	vi.resetModules();
	return (await import("./layout.svelte")).layout;
}

afterEach(() => vi.unstubAllGlobals());

describe("좁은 배치 판정", () => {
	it("휴대폰 세로는 좁은 배치", async () => {
		expect((await load("android", { width: 412, height: 915 })).narrow).toBe(true);
	});

	it("휴대폰 가로(폭 900px 넘음)도 좁은 배치", async () => {
		expect((await load("android", { width: 915, height: 412 })).narrow).toBe(true);
	});

	it("가로로도 높이가 넉넉한 태블릿은 데스크톱 배치", async () => {
		expect((await load("android", { width: 1280, height: 800 })).narrow).toBe(false);
	});

	it("데스크톱은 높이가 낮아도 창 폭으로만 정함", async () => {
		expect((await load("windows", { width: 1280, height: 500 })).narrow).toBe(false);
		expect((await load("windows", { width: 800, height: 500 })).narrow).toBe(true);
	});
});
