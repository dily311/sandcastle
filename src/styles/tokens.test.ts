/// <reference types="node" />
import { spawnSync } from "node:child_process";
import { globSync, readFileSync } from "node:fs";
import { describe, expect, it } from "vitest";

const run = (name: string) => {
	const { stdout, status } = spawnSync(process.execPath, [`src/lib/design/check/${name}.mjs`], { encoding: "utf8" });
	return { said: stdout, status };
};
describe("디자인 검사", () => {
	it("테마마다 글자와 바탕이 4.5:1을 넘는다", () => expect(run("check-contrast")).toMatchObject({ status: 0 }));
	it("부품은 값을 직접 적지 않고 있는 토큰만 쓴다", () => {
		const { said, status } = run("check-tokens");
		expect(said).toMatch(/^이상 없음/);
		expect(status).toBe(0);
	});
	it("검사가 앱의 부품을 모두 본다", () => {
		expect(globSync("src/{app,pages,ui}/**/*.svelte").length).toBeGreaterThan(100);
		expect(readFileSync("src/lib/design/check/check-tokens.mjs", "utf8")).toContain("app,pages,ui");
	});
});
