import { describe, expect, it } from "vitest";
import { linesOf, mask, wrap } from "./card";
import { rangeOf, replaced } from "./passages";

const read = (lines: ReturnType<typeof linesOf>) => lines.map(l => l.runs.map(r => (r.bold ? `**${r.text}**` : r.italic ? `*${r.text}*` : r.text)).join("") + (l.ends ? "¶" : ""));
/** Every letter is one wide. */
const letters = ({ text }: { text: string }) => text.length;

describe("이미지 카드", () => {
	it("글의 모양과 문단을 지킨다", () => {
		expect(read(linesOf("*돌아본다.* **왔구나.**\n둘째 줄\n\n다음 문단"))).toEqual(["*돌아본다.* **왔구나.**", "둘째 줄¶", "다음 문단¶"]);
	});
	it("낱말에서 줄을 바꾸고, 혼자 너무 긴 낱말만 자른다", () => {
		const [line] = linesOf("하나 둘 셋 아주아주아주긴말");
		expect(read(wrap(line, 5, letters)).map(l => l.trim())).toEqual(["하나 둘", "셋", "아주아주아", "주긴말¶"]);
	});
	it("가릴 낱말과 바꿀 낱말은 카드에만 적용된다", () => {
		expect(mask("유나가 서점에 갔다", "서점", "유나=그 사람")).toBe("그 사람가 ○○에 갔다");
	});
});
describe("고른 글 다시 찾기", () => {
	it("문단 사이의 줄바꿈이 달라도 찾는다", () => {
		const root = document.createElement("div");
		root.innerHTML = "<p>바람이 <em>멎었다.</em></p><p>항구의 불빛</p>";
		expect(rangeOf(root, "멎었다.\n항구의")?.toString()).toBe("멎었다.항구의");
		expect(rangeOf(root, "없는 말")).toBeNull();
	});
});
describe("고른 글만 고치기", () => {
	it("모양 표시를 지나쳐 찾고, 고른 자리만 바꾼다", () => {
		expect(replaced("비가 **왔다**. 또 비가 왔다.", "비가 왔다", 0, "눈이 왔다")).toBe("눈이 왔다. 또 비가 왔다.");
		expect(replaced("비가 **많이 왔다**.", "비가 많이", 0, "눈이")).toBe("눈이 **왔다**.");
		expect(replaced("**비가 왔다** 그쳤다.", "왔다 그쳤다", 0, "온다")).toBe("**비가** 온다.");
		expect(replaced("비가 온다. 또 비가 온다.", "비가", 1, "눈이")).toBe("비가 온다. 또 눈이 온다.");
		expect(replaced("비가 온다.", "눈이", 0, "해가")).toBeNull();
	});
});
