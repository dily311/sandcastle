import { describe, expect, it, vi } from "vitest";
import { renderMarkdown, renderUiHtml } from "./markdown";
import { renderMedia } from "./media";
import { sanitizeHtml } from "./sanitize";

vi.mock("@tauri-apps/api/core", () => ({ convertFileSrc: () => "http://htmlview.localhost/media" }));

describe("대화 외부 미디어", () => {
	it("마크다운을 그리거나 허용을 철회한 상태에서는 주소를 활성화하지 않는다", () => {
		const html = renderMarkdown("![사진](https://example.org/test.png?a=1&b=2)");
		expect(html).not.toMatch(/src=|<iframe/);
		const host = document.createElement("template");
		host.innerHTML = renderMedia(html, true);
		const frame = host.content.querySelector("iframe")!;
		expect(frame.getAttribute("sandbox")).toBe("allow-scripts");
		expect(frame.title).toBe("사진");
		expect(new URLSearchParams(new URL(frame.src).hash.slice(1)).get("src")).toBe(
			"https://example.org/test.png?a=1&b=2",
		);
		expect(renderMedia(html, false)).toBe(html);
	});

	it("동영상과 오디오는 허용된 프레임에서만 표시한다", () => {
		const html = renderUiHtml(
			'<video autoplay src="https://example.org/a"></video><audio><source src="https://example.org/b"></audio>',
		);
		expect(html).not.toMatch(/autoplay|src=|<iframe/);
		const out = renderMedia(html, true);
		expect(out).toContain("kind=video");
		expect(out).toContain("kind=audio");
	});

	it("HTTP와 자격 증명, 위조한 표식과 이벤트 속성을 거른다. 내장 그림은 보존한다", () => {
		const html = sanitizeHtml(
			'<img src="http://e.co/x"><video src="https://u:p@e.co/v"></video><span data-sc-media="img" data-url="https://e.co"></span><img src="data:image/png;base64,aA==" onerror="alert(1)">',
		);
		expect(renderMedia(html, true)).not.toMatch(/iframe|onerror|e\.co/);
		expect(html).toContain("data:image/png");
	});
});
