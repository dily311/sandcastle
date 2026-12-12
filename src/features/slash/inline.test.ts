import { describe, expect, it } from "vitest";
import { renderInlineScripts, unwrapScript } from "./inline";

describe("메시지 안의 STscript", () => {
	it("단독 입력만 명시적인 슬래시 실행으로 푼다", () => {
		expect(unwrapScript(" <% /echo ok %> ")).toBe("/echo ok");
		expect(unwrapScript("<% /echo A %> <% /echo B %>")).toBe("<% /echo A %> <% /echo B %>");
		expect(unwrapScript("<% code() %>")).toBe("<% code() %>");
	});
	it("여러 블록에서 매크로와 파이프를 쓰고 대화 변수를 바꾸지 않는다", async () => {
		const variables = { hp: "3" };
		const result = await renderInlineScripts("HP <% /getvar hp | /add {{pipe}} 2 %> <% /setvar key=hp 7 %><% /echo {{getvar::hp}} %>", { variables });
		expect(result).toBe("HP 5 7");
		expect(variables.hp).toBe("3");
	});
	it("재표시할 때 실행이나 삭제, 유료 요청을 시도하지 않고 코드 예시도 유지한다", async () => {
		for (const s of ["<% /gen hello %>", "<% /send hello %>", "<% /del 1 %>", "<% /run test %>", "`<% /add 2 3 %>`", "<% /if left=1 right=1 {: /gen yes :} %>"]) {
			expect(await renderInlineScripts(s)).toBe(s);
		}
	});
	it("HTML을 실행하지 않고 조건식과 이름을 출력한다", async () => {
		expect(await renderInlineScripts("<%= /if left=1 right=1 {: /echo {{char}} :} %>", { char: "<A>" })).toBe("&lt;A&gt;");
	});
	it("HTML 속성, 스크립트, 미디어 URL에 대화 값을 넣지 않는다", async () => {
		const tag = "<% /getvar hp %>";
		for (const s of [`<img src="${tag}">`, `<script>${tag}</script>`, `![](${tag})`, `https://example.org/${tag}`]) {
			expect(await renderInlineScripts(s, { variables: { hp: "42" } })).toBe(s);
		}
	});
	it("실패한 블록의 임시 변수 변경을 버리고 과도한 목록 확장을 막는다", async () => {
		const block = "<% /setvar key=hp 9 | /var key=x index=10000 a %>";
		expect(await renderInlineScripts(block + " <% /getvar hp %>", { variables: { hp: "3" } })).toBe(block + " 3");
	});
});
