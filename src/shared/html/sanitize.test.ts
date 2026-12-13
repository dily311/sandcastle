import { render } from "@testing-library/svelte";
import { describe, expect, it } from "vitest";
import RichText from "$/features/scene/RichText.svelte";
import { renderMarkdown, renderUiHtml } from "./markdown";
import { htmlWithBreaks, sanitizeHtml } from "./sanitize";

describe("코드 블록 밖 HTML 거르기", () => {
	it("details·표 같은 UI는 남기고 스크립트·이벤트 속성은 뺀다", () => {
		const out = sanitizeHtml(
			'<details open><summary onclick="x()">상태</summary><div class="hp" style="color:red">HP 80</div><script>alert(1)</script></details>',
		);
		expect(out).toBe('<details open=""><summary>상태</summary><div class="hp" style="color:red">HP 80</div></details>');
	});

	it("iframe·폼·스타일 시트는 내용째, 모르는 태그는 껍데기만", () => {
		expect(
			sanitizeHtml('<iframe src="x"></iframe><form><input></form><style>body{}</style><marquee>흐름</marquee>'),
		).toBe("흐름");
	});

	it("링크는 글자로, 그림은 https·data만, 위험한 CSS는 뺀다", () => {
		expect(sanitizeHtml('<a href="https://x.y" target="_blank">가기</a>')).toBe(
			'<span title="https://x.y" class="html-link">가기</span>',
		);
		expect(sanitizeHtml('<img src="javascript:x"><img src="https://a/b.png">')).toBe(
			'<img loading="lazy"><span data-sc-media="img" data-url="https://a/b.png"></span>',
		);
		expect(sanitizeHtml('<div style="position: fixed; top:0; background:url(https://t)">덮기</div>')).toBe(
			'<div style="top:0">덮기</div>',
		);
	});

	it("줄바꿈은 <br>로, 블록 태그 앞뒤는 그대로", () => {
		expect(htmlWithBreaks("<details>\n<summary>상태</summary>\nHP 80\nMP 20\n</details>")).toBe(
			"<details>\n<summary>상태</summary>\nHP 80<br>\nMP 20\n</details>",
		);
	});

	it("renderMarkdown and renderUiHtml never leave executable scripts or event handlers", () => {
		const xss =
			'<script>window.__xss = 1</script><img src=x onerror="alert(1)"><svg onload="alert(2)"></svg><a href="javascript:alert(3)">click</a>';
		for (const html of [renderMarkdown(xss), renderMarkdown(xss, { allowHtml: true }), renderUiHtml(xss)]) {
			const tpl = document.createElement("template");
			tpl.innerHTML = html;
			expect(tpl.content.querySelector("script, svg, iframe, a")).toBeNull();
			for (const el of tpl.content.querySelectorAll("*")) {
				for (const attr of [...el.attributes]) {
					expect(attr.name.toLowerCase().startsWith("on")).toBe(false);
					expect(attr.value.toLowerCase()).not.toContain("javascript:");
				}
			}
		}
		for (const html of [renderMarkdown(xss, { allowHtml: true }), renderUiHtml(xss)]) {
			expect(html).not.toMatch(/<script|onerror|onload|javascript:|<svg/i);
		}
	});

	it("RichText renders markdown and blocks raw HTML script execution", () => {
		const { container } = render(RichText, {
			props: {
				text: '**강조** 그리고 `코드`\n\n<script>window.__pwned = true</script><img src="x" onerror="window.__pwned = true">',
			},
		});
		expect(container.querySelector("strong")?.textContent).toBe("강조");
		expect(container.querySelector("code")?.textContent).toBe("코드");
		expect(container.querySelector("script")).toBeNull();
		expect(container.querySelector("[onerror]")).toBeNull();
		expect((window as unknown as { __pwned?: boolean }).__pwned).toBeUndefined();
	});

	it("RichText with allowHtml sanitizes dangerous elements and attributes", () => {
		const { container } = render(RichText, {
			props: {
				text: '<details open><summary onclick="alert(1)">열기</summary><script>alert(2)</script>내용</details>',
				allowHtml: true,
			},
		});
		expect(container.querySelector("details")).not.toBeNull();
		expect(container.querySelector("summary")?.getAttribute("onclick")).toBeNull();
		expect(container.querySelector("script")).toBeNull();
	});
});
