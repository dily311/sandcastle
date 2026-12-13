// @vitest-environment jsdom
import { describe, expect, it } from "vitest";
import { shouldDrag } from "./dragAnywhere";

function make(html: string) {
	const d = document.createElement("div");
	d.innerHTML = html;
	return d;
}

describe("창 어디든 끌기 (5-J-1)", () => {
	it("빈 곳은 끌고, 단추·입력칸·글자는 그대로", () => {
		const root = make(`<div class="list"><div id="gap"></div><button id="b"><span id="in">x</span></button><textarea id="t"></textarea><p id="p">안녕</p><div id="row"><span>이름</span></div></div>`);
		expect(shouldDrag(root.querySelector("#gap"))).toBe(true);
		expect(shouldDrag(root.querySelector("#row"))).toBe(true);
		expect(shouldDrag(root.querySelector("#b"))).toBe(false);
		expect(shouldDrag(root.querySelector("#in"))).toBe(false);
		expect(shouldDrag(root.querySelector("#t"))).toBe(false);
		expect(shouldDrag(root.querySelector("#p"))).toBe(false);
		expect(shouldDrag(null)).toBe(false);
	});
});
