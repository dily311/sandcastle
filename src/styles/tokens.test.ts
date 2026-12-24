/// <reference types="node" />
import { globSync, readFileSync } from "node:fs";
import { describe, expect, it } from "vitest";
import { NARROW } from "$/ui/screen";

const hues = ["red", "pink", "orange", "yellow", "green", "sky", "blue", "purple"];
// Read from the disk: the test runner replaces style sheets with nothing.
const tokens = readFileSync("src/styles/tokens.css", "utf8");
const files = globSync("src/{app,pages,ui,styles}/**/*.{svelte,css}")
	.map(file => file.replaceAll("\\", "/"))
	.filter(file => file !== "src/styles/tokens.css")
	.map(file => [file, readFileSync(file, "utf8")] as const);

describe("색 토큰", () => {
	it("모든 테마가 같은 이름의 색을 정한다", () => {
		const themes = [...tokens.matchAll(/\[data-theme="(\w+)"\]\[data-mode="(\w+)"\] \{([^}]*)\}/g)];
		expect(themes.length).toBeGreaterThanOrEqual(4);
		const names = (block: string) => [...block.matchAll(/--([\w-]+):/g)].map(m => m[1]).sort();
		const made = names(/\n:root,\n\[data-theme\] \{([^}]*)\}/.exec(tokens)![1]);
		const own = (block: string) => names(block).filter(name => !made.includes(name));
		for (const [, theme, mode, block] of themes) {
			// What a theme leaves out has to be made from the rest.
			expect(own(block), `${theme} ${mode}`).toEqual(own(themes[0][3]));
			for (const hue of hues) expect(names(block)).toEqual(expect.arrayContaining([hue, `${hue}-soft`]));
		}
	});
	it("좁은 화면의 기준은 어디서나 같다", () => {
		const widths = new Set(files.flatMap(([, text]) => [...text.matchAll(/@media \(max-width: ([^)]+)\)/g)].map(m => m[1])));
		expect([...widths]).toEqual([/max-width: ([^)]+)/.exec(NARROW)![1]]);
	});
	it("공용 부품은 대화 페이지를 모른다", () => {
		const knowing = files.filter(([file, text]) => file.startsWith("src/ui/") && /from "\$\/pages\/story/.test(text));
		expect(knowing.map(([file]) => file)).toEqual([]);
	});
	it("부품은 색을 직접 적지 않고 토큰을 쓴다", () => {
		const own = files.flatMap(([file, text]) => {
			const styles = file.endsWith(".svelte") ? (/<style>([\s\S]*)<\/style>/.exec(text)?.[1] ?? "") : text;
			return (styles.match(/#[0-9a-f]{3,8}\b|\b(?:rgb|hsl)a?\(/gi) ?? []).map(color => `${file}: ${color}`);
		});
		// The old test harness keeps its own dark frame.
		expect(files.length).toBeGreaterThan(40);
		expect(own.filter(line => !line.startsWith("src/app/App.svelte"))).toEqual([]);
	});
});
