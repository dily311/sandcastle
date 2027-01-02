/// <reference types="node" />
import { readFileSync } from "node:fs";
import { join } from "node:path";
import { cleanup, fireEvent, render } from "@testing-library/svelte";
import { afterEach, describe, expect, it, vi } from "vitest";
import type { CardNodeV1 as Node } from "$/lib/bindings";
import { contrast } from "$/app/themes";
import Rendered from "./Rendered.svelte";
import { chosenOf, columnsOf, isPage, pageOf, tableOf, toneOf } from "./rendered";

const { mockApp } = vi.hoisted(() => ({
	mockApp: {
		person: () => undefined,
		library: {
			all: () => [],
		},
	},
}));

vi.mock("$/app/state.svelte", () => ({
	useApp: () => mockApp,
}));

afterEach(cleanup);

const choice = (text: string): Node => ({ kind: "choice", text, props: {}, children: [] });
const node = (kind: Node["kind"], props: Record<string, string> = {}, text = "", children: Node[] = []): Node => ({
	kind,
	text,
	props,
	children,
});

const readTheme = (rel: string) =>
	readFileSync(join(process.cwd(), "src/lib/design/themes", rel), "utf8").replace(/\/\*[\s\S]*?\*\//g, "");

const resolveVar = (value: string, vars: Record<string, string>): string => {
	const match = /^var\((--[\w-]+)\)$/.exec(value.trim());
	return match && vars[match[1]] ? resolveVar(vars[match[1]], vars) : value.trim();
};

const parseVars = (css: string) =>
	Object.fromEntries([...css.matchAll(/(--[\w-]+)\s*:\s*([^;]+);/g)].map(([, name, val]) => [name, val.trim()]));

describe("서식이 있는 글", () => {
	it("코드 블록에 든 HTML도 화면으로 보고, 말 속의 꺾쇠는 글이다", () => {
		expect(isPage("3 < 5 이고 <3")).toBe(false);
		expect(isPage("```html\n<div>체력</div>\n```")).toBe(true);
		const page = pageOf("**안녕**\n\n```html\n<div>체력\n\n80</div>\n```");
		expect(page).toContain("<strong>안녕</strong>");
		expect(page).toMatch(/<div>체력\s*80<\/div>/);
		expect(page).not.toContain("<code");
	});
	it("고른 선택지는 다음에 한 말과 같은 것이다", () => {
		const nodes: Node[] = [{ kind: "box", text: "", props: {}, children: [choice("간다"), choice("남는다")] }];
		expect(chosenOf(nodes, " 남는다 ")).toBe("남는다");
		expect(chosenOf(nodes, "글쎄")).toBeNull();
	});
	it("모르는 색 이름은 아무 색도 아니다", () => {
		expect(toneOf("Legendary")).toBe("yellow");
		expect(toneOf("url(evil)")).toBe("gray");
	});
});

describe("답장 속 표와 격자", () => {
	it("막대로 나눈 줄을 표로 읽고, 빠진 칸은 비워 둔다", () => {
		expect(tableOf("| 물건 | 값 |\n|---|--:|\n| 빵 | 3 |\n| 물 |\n합계는 없다")).toEqual({ head: ["물건", "값"], rows: [["빵", "3"], ["물", ""]], align: ["start", "end"], rest: "합계는 없다" });
	});
	it("줄이 없으면 머리 없는 표이고, 칸 안의 막대는 글이다", () => {
		expect(tableOf("체력 | 80\na\\|b | -")).toMatchObject({ head: null, rows: [["체력", "80"], ["a|b", "-"]] });
		expect(tableOf("그냥 글")).toBeNull();
	});
	it("칸 수는 하나에서 넷까지다", () => {
		expect([undefined, "3", "99", "-2", "url(x)"].map(columnsOf)).toEqual([2, 3, 4, 1, 2]);
	});
});

describe("이야기 카드 렌더러(Rendered.svelte)", () => {
	it("여러 부품으로 만든 화면을 그리고, 버튼을 누르면 그 말을 보낸다", async () => {
		const onchoose = vi.fn();
		const word = (text: string) => node("markdown", {}, text);
		const nodes: Node[] = [
			node("box", { title: "상태" }, "", [
				node("grid", { columns: "3" }, "", [node("stat", { label: "레벨", value: "12", note: "+1" }), node("gauge", { label: "체력", value: "30", max: "40" })]),
				node("row", {}, "", [node("text", { bold: "true" }, "", [word("오래된 열쇠")]), node("badge", { tone: "rare" }, "", [word("희귀")])]),
				node("table", { title: "가방" }, "", [word("| 물건 | 값 |\n|---|--:|\n| **빵** | 3 |")]),
				node("fold", { title: "뒷면" }, "", [word("지워진 이름")]),
				node("stack", { direction: "row" }, "", [node("button", { tone: "gold" }, "빵을 산다", [word("산다")])]),
			]),
		];
		const { container, getByRole, getByText, rerender } = render(Rendered, { nodes, onchoose });
		expect(getByText("상태")).toHaveAttribute("data-part", "card-title");
		// The engine gives the words of a part as what is inside it.
		expect(getByText("희귀")).toHaveAttribute("data-part", "card-badge");
		expect(container.querySelector("[data-part='card-grid']")).toHaveAttribute("data-columns", "3");
		expect(container.querySelector<HTMLElement>("[data-part='card-bar']")!.style.getPropertyValue("--share")).toBe("0.75");
		expect(getByRole("columnheader", { name: "값" })).toHaveAttribute("data-align", "end");
		expect(getByRole("cell", { name: "빵" }).querySelector("strong")).not.toBeNull();
		expect(container.querySelector("details")!.open).toBe(false);
		await fireEvent.click(getByRole("button", { name: "산다" }));
		expect(onchoose).toHaveBeenCalledWith("빵을 산다");
		// Later it stays to be seen, unlike a choice that was not taken.
		await rerender({ nodes, onchoose: null, answer: "다른 말" });
		expect(getByRole("button", { name: "산다" })).toBeDisabled();
	});
	it("모든 이야기 카드 요소에 안정적인 data-part 및 data-tone 속성을 부여한다", async () => {
		const onchoose = vi.fn();
		const nodes: Node[] = [
			node("box", { tone: "legendary" }, "", [
				node("row", { align: "center" }, "", [
					node("text", { bold: "true", size: "large" }, "황금 열쇠"),
					node("badge", { tone: "rare" }, "희귀"),
				]),
				node("divider"),
				node("gauge", { label: "내구도", value: "75", max: "100", tone: "good" }),
				node("image", { alt: "녹슨 황금 열쇠 그림" }),
				node("box", { tone: "paper" }, "", [
					node("text", { italic: "true", muted: "true" }, "오래된 쪽지"),
				]),
				node("choice", {}, "열쇠를 챙긴다"),
				node("choice", {}, "그냥 둔다"),
			]),
		];

		const { container } = render(Rendered, { nodes, onchoose });

		const cards = container.querySelectorAll<HTMLElement>("[data-part='card']");
		expect(cards).toHaveLength(2);
		expect(cards[0].dataset.tone).toBe("yellow");
		expect(cards[1].dataset.tone).toBe("paper");

		const row = container.querySelector<HTMLElement>("[data-part='card-row']");
		expect(row).not.toBeNull();
		expect(row).toHaveClass("center");

		const texts = container.querySelectorAll<HTMLElement>("[data-part='card-text']");
		expect(texts).toHaveLength(2);
		expect(texts[0]).toHaveClass("words", "bold", "large");
		expect(texts[1]).toHaveClass("words", "italic", "muted");

		const badge = container.querySelector<HTMLElement>("[data-part='card-badge']");
		expect(badge).not.toBeNull();
		expect(badge?.dataset.tone).toBe("blue");
		expect(badge?.textContent).toBe("희귀");

		const bar = container.querySelector<HTMLElement>("[data-part='card-bar']");
		expect(bar).not.toBeNull();
		expect(bar?.dataset.tone).toBe("green");

		const progress = container.querySelector<HTMLProgressElement>("[data-part='card-progress']");
		expect(progress).not.toBeNull();
		expect(progress?.value).toBe(75);

		expect(container.querySelector("[data-part='card-divider']")).not.toBeNull();

		const image = container.querySelector<HTMLElement>("[data-part='card-image']");
		expect(image).not.toBeNull();
		expect(image?.textContent).toBe("녹슨 황금 열쇠 그림");

		const choices = container.querySelectorAll<HTMLButtonElement>("[data-part='card-choice']");
		expect(choices).toHaveLength(2);
		expect(choices[0].hasAttribute("data-chosen")).toBe(false);
		await fireEvent.click(choices[0]);
		expect(onchoose).toHaveBeenCalledWith("열쇠를 챙긴다");
	});

	it("이미 선택한 선택지에는 data-chosen 속성을 붙이고 나머지는 숨긴다", () => {
		const nodes: Node[] = [
			node("box", {}, "", [
				node("choice", {}, "문을 연다"),
				node("choice", {}, "돌아선다"),
			]),
		];

		const { container } = render(Rendered, { nodes, answer: "문을 연다" });
		const choices = container.querySelectorAll<HTMLButtonElement>("[data-part='card-choice']");
		expect(choices).toHaveLength(1);
		expect(choices[0].textContent).toBe("문을 연다");
		expect(choices[0].hasAttribute("data-chosen")).toBe(true);
		expect(choices[0]).toBeDisabled();
	});
});

describe("테마별 이야기 카드 CSS 계약", () => {
	const signatureThemes: { file: string; selectors: string[] }[] = [
		{ file: "ticket/theme.css", selectors: ["[data-theme^='ticket']"] },
		{ file: "entry/theme.css", selectors: ["[data-theme^='bloom']", "[data-theme^='garden']"] },
		{ file: "wave/theme.css", selectors: ["[data-theme^='wave']"] },
		{ file: "swiss/theme.css", selectors: ["[data-theme='swiss']"] },
		{ file: "watercolor/theme.css", selectors: ["[data-theme='watercolor']"] },
		{ file: "dither-cloud/theme.css", selectors: ["[data-theme='dither-cloud']"] },
		{ file: "pixel-dusk/theme.css", selectors: ["[data-theme='pixel-dusk']"] },
		{ file: "pixel-dungeon/theme.css", selectors: ["[data-theme='pixel-dungeon']"] },
		{ file: "terminal/theme.css", selectors: ["[data-theme='terminal']"] },
	];

	const fallbackThemeFiles = [
		"white/theme.css",
		"white/dark.css",
		"butter/theme.css",
		"butter/dark.css",
		"kakao/theme.css",
		"kakao/dark.css",
		"soft.css",
	];

	it("시그니처 테마 9개 파일(10개 테마 ID)이 모두 이야기 카드 규칙을 정의한다", () => {
		for (const { file, selectors } of signatureThemes) {
			const css = readTheme(file);
			for (const selector of selectors) {
				expect(css, `${file} should target ${selector}`).toContain(selector);
			}
			for (const part of ["card", "card-title", "card-stat", "card-table", "card-badge", "card-progress", "card-divider", "card-button", "card-choice"]) {
				expect(css, `${file} should style [data-part='${part}']`).toContain(`[data-part='${part}']`);
			}
			expect(css, `${file} should style paper cards`).toContain("[data-part='card'][data-tone='paper']");
			expect(css, `${file} should not rely on !important for card rules`).not.toMatch(/\[data-part='card[\w-]*'\][^}]*!important/);
		}
	});

	it("카드의 면과 버튼에는 색이 없고, 나머지 색은 테마의 색상 토큰에서 온다", () => {
		const base = readFileSync(join(process.cwd(), "src/pages/story/Rendered.svelte"), "utf8");
		for (const tone of ["green", "blue", "purple", "yellow", "red"]) for (const part of ["fill", "soft", "text"]) expect(base).toContain(`var(--color-${tone}-${part})`);
		const files = signatureThemes.map(({ file }) => readTheme(file));
		for (const css of [base, ...files]) {
			expect(css).not.toMatch(/border-left: [^;]*--tone/);
			expect(css).not.toMatch(/color-mix\([^;]*--tone/);
		}
		const button = /\n\t\.button \{([^}]*)\}/.exec(base)![1];
		expect(button).toContain("--press-rest: var(--color-text);");
		for (const css of files) for (const [, body] of css.matchAll(/\[data-part='card-button'\][^{,]*\{([^}]*)\}/g)) expect(body).not.toMatch(/--tone|--color-accent/);
	});

	it("기본 폴백 테마(white, butter, kakao, soft)는 이야기 카드 오버라이드를 두지 않는다", () => {
		for (const file of fallbackThemeFiles) {
			const css = readTheme(file);
			expect(css, `${file} must keep default Rendered.svelte card styling`).not.toContain("[data-part='card");
		}
	});

	it("paper 카드에 직접 색을 지정한 테마(pixel-dusk, pixel-dungeon)는 모든 글자/바탕 대비가 4.5:1 이상이다", () => {
		for (const file of ["pixel-dusk/theme.css", "pixel-dungeon/theme.css"]) {
			const css = readTheme(file);
			const rootMatch = /^\[data-theme='[\w-]+'\]\s*\{([^{}]*)\}/m.exec(css);
			expect(rootMatch, `${file} root block`).not.toBeNull();
			const rootVars = parseVars(rootMatch![1]);

			const paperMatch = /\[data-part='card'\]\[data-tone='paper'\]\s*\{([^{}]*)\}/.exec(css);
			expect(paperMatch, `${file} paper card block`).not.toBeNull();
			const paperBody = paperMatch![1];
			const paperVars = { ...rootVars, ...parseVars(paperBody) };

			const bgMatch = /background\s*:\s*([^;]+);/.exec(paperBody);
			expect(bgMatch, `${file} paper background`).not.toBeNull();
			const bg = resolveVar(bgMatch![1], paperVars);
			const text = resolveVar(paperVars["--color-text"], paperVars);
			const textSoft = resolveVar(paperVars["--color-text-soft"], paperVars);
			const main = resolveVar(paperVars["--color-main"], paperVars);
			const sunken = resolveVar(paperVars["--color-sunken"], paperVars);

			for (const hex of [bg, text, textSoft, main, sunken]) {
				expect(hex, `${file} resolved hex`).toMatch(/^#[0-9a-f]{6}$/i);
			}
			expect(contrast(text, bg), `${file} text on paper bg`).toBeGreaterThanOrEqual(4.5);
			expect(contrast(textSoft, bg), `${file} muted text on paper bg`).toBeGreaterThanOrEqual(4.5);
			expect(contrast(text, main), `${file} text on paper nested main`).toBeGreaterThanOrEqual(4.5);
			expect(contrast(text, sunken), `${file} text on paper badge/sunken`).toBeGreaterThanOrEqual(4.5);
			expect(contrast(textSoft, sunken), `${file} muted text on paper sunken`).toBeGreaterThanOrEqual(4.5);
		}
	});
});
