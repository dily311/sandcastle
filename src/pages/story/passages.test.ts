import { describe, expect, it } from "vitest";
import { spanOf } from "./passages";

describe("고른 글이 원문에서 서 있는 곳", () => {
	const cut = (body: string, text: string, before = "") => {
		const span = spanOf(body, { text, before });
		return span && body.slice(span.from, span.to);
	};
	it("강조 표시와 줄바꿈, 보이지 않는 명령을 건너 찾는다", () => {
		expect(cut('비가 *그쳤다*. "우산은?"', "그쳤다")).toBe("그쳤다");
		expect(cut("비가 *그쳤다*.\n\n**유나**가 웃었다.", "그쳤다.\n유나가")).toBe("그쳤다*.\n\n**유나**가");
		expect(cut("문이 <bgm>전투</bgm>열렸다.", "문이 열렸다")).toBe("문이 <bgm>전투</bgm>열렸다");
		expect(cut("<recall>전투</recall>전투가 시작됐다.", "전투가")).toBe("전투가");
	});
	it("같은 말이 여럿이면 고른 자리의 것을 찾는다", () => {
		const body = "그래. *잠시 뒤* 그래. 끝까지 그래.";
		const from = (before: string) => spanOf(body, { text: "그래", before })?.from;
		expect([from(""), from("그래. 잠시 뒤 "), from("그래. 잠시 뒤 그래. 끝까지 ")]).toEqual([0, body.indexOf("그래", 3), body.lastIndexOf("그래")]);
	});
	it("원문에 없는 말은 찾지 못한다", () => {
		expect(cut("비가 그쳤다.", "눈이 왔다")).toBeNull();
		expect(cut("비가 그쳤다.", "  ")).toBeNull();
	});
});
