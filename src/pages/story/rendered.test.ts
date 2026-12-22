import { describe, expect, it } from "vitest";
import type { CardNodeV1 as Node } from "$/lib/bindings";
import { chosenOf, isPage, pageOf, toneOf } from "./rendered";

const choice = (text: string): Node => ({ kind: "choice", text, props: {}, children: [] });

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
