import { describe, expect, it } from "vitest";
import { introPage } from "./introduction";

describe("introPage", () => {
	it("태그가 없는 글은 마크다운으로 둔다", () => {
		for (const text of ["**굵게** 3 < 5", "<3 좋아해요", "<이름>에게", ""]) expect(introPage(text)).toEqual({ html: null, scripts: false });
	});
	it("태그로 시작하면 쓴 그대로 한 페이지다", () => {
		const text = "<style>p{color:red}</style>\n\n    <p>글</p>";
		expect(introPage(text)).toEqual({ html: text, scripts: false });
	});
	it("글 사이의 태그는 마크다운과 함께 그린다", () => {
		const { html, scripts } = introPage("# 제목\n\n<div class=\"a\">글</div>");
		expect(html).toContain("<h1");
		expect(html).toContain('<div class="a">글</div>');
		expect(scripts).toBe(false);
	});
	it("스크립트는 어떻게 넣어도 알아본다", () => {
		for (const text of ["<script>1</script>", "<SCRIPT src=x></SCRIPT>", '<div onclick="go()">a</div>', "<img src=x onerror=go()>"]) expect(introPage(text).scripts).toBe(true);
	});
});
