import { describe, expect, it } from "vitest";
import { toBlocks } from "$features/character/format";
import { extractFootnotes } from "./footnotes";

const htmlOf = (s: string) => toBlocks(s).map((b) => (b.kind === "md" ? b.html : "")).join("");

describe("각주 (M56)", () => {
	it("정의 줄은 빼고 참조는 위첨자 번호, 끝에 목록", () => {
		const html = htmlOf("성문[^a]이 열렸다.\n\n[^a]: 북쪽 성문");
		expect(html).toContain('<sup class="fn-ref" title="북쪽 성문">1</sup>');
		expect(html).toContain('<ol class="footnotes"><li title="[^a]"><p>북쪽 성문</p>');
		expect(html).not.toContain("[^a]:");
	});
	it("처음 나온 순서로 번호, 같은 각주는 같은 번호", () => {
		const { text, notes } = extractFootnotes("가[^y] 나[^x] 다[^y]\n[^x]: 엑스\n[^y]: 와이");
		expect(notes.map((n) => [n.n, n.id])).toEqual([[1, "y"], [2, "x"]]);
		expect(text).toBe("가1 나2 다1");
	});
	it("정의가 없는 참조·코드 안은 그대로", () => {
		const { text, notes } = extractFootnotes("가[^1] `[^2]`\n```\n[^2]: 코드\n```\n[^2]: 노트");
		expect(notes).toHaveLength(1);
		expect(text).toContain("가[^1] `[^2]`");
		expect(text).toContain("[^2]: 코드");
	});
	it("들여 쓴 다음 줄은 각주에 이어 붙임", () => {
		expect(extractFootnotes("a[^n]\n[^n]: 첫 줄\n    둘째 줄").notes[0].text).toBe("첫 줄\n둘째 줄");
	});
	it("각주가 없으면 글 그대로", () => {
		expect(extractFootnotes("[^1] 정의 없음").notes).toEqual([]);
	});
});
