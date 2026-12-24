import { describe, expect, it } from "vitest";
import { markdown, type Mark } from "./markdown";

const text = (value: string): Mark => ({ kind: "text", text: value });
const line = (source: string) => {
	const [first] = markdown(source);
	return first.kind === "paragraph" ? first.children : [first];
};

describe("이야기 글", () => {
	it("행동과 굵은 글씨를 나눈다", () => {
		expect(line("*웃는다.* 안녕")).toEqual([{ kind: "em", children: [text("웃는다.")] }, text(" 안녕")]);
	});
	it("닫는 표시 뒤에 한글이 바로 와도 굵게 한다", () => {
		expect(line('**"안녕"**하고 말했다')).toEqual([{ kind: "strong", children: [{ kind: "said", text: '"안녕"' }] }, text("하고 말했다")]);
	});
	it("물결표 하나는 늘인 말이다", () => {
		expect(line("안녕~ 뭐해~").map(m => (m.kind === "text" ? m.text : m.kind)).join("")).toBe("안녕~ 뭐해~");
	});
	it("문단 밑의 줄은 제목이 아니라 장면 나누기다", () => {
		expect(markdown("밤이 왔다.\n---").map(m => m.kind)).toEqual(["paragraph", "rule"]);
	});
	it("HTML은 글자로 남는다", () => {
		expect(JSON.stringify(markdown('<img src=x onerror="alert(1)">'))).toContain("onerror");
		expect(markdown("<script>x</script>").every(m => m.kind === "text")).toBe(true);
	});
	it("쓰는 중인 글도 읽는다", () => {
		for (const part of ["*웃", "**", "```js\nlet", "| a |", "- "]) expect(() => markdown(part)).not.toThrow();
	});
});
