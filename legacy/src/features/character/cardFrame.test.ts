import { describe, expect, it } from "vitest";
import { buildFrameSvg, fillFrame, frameBodyHtml, sanitizeFrameCss, STARTER_FRAME, type FrameVars } from "./cardFrame";

const vars: FrameVars = { bg: "#fff", text: "#111", muted: "#666", accent: "#36f", font: "serif", size: 48, bold: 500, lineHeight: 1.6, paragraph: 0.8, align: "left", shadow: false };

describe("fillFrame (카드 프레임 자리표시자)", () => {
	it("값이 있을 때만 #구역, 없을 때만 ^구역", () => {
		const html = "{{#speaker}}<b>{{speaker}}</b>{{/speaker}}{{^caption}}<i>없음</i>{{/caption}}{{text}}";
		expect(fillFrame(html, { text: "<p>안녕</p>", speaker: "아리아" })).toBe('<b>아리아</b><i>없음</i><div class="card-text"><p>안녕</p></div>');
		expect(fillFrame(html, { text: "<p>안녕</p>", caption: "오늘" })).toBe('<div class="card-text"><p>안녕</p></div>');
	});
	it("이름·작은 글씨는 글자로 (태그가 되지 않음)", () => {
		expect(fillFrame("{{speaker}}", { text: "", speaker: '<img src=x onerror="alert(1)">' })).toBe("&lt;img src=x onerror=&quot;alert(1)&quot;&gt;");
	});
});

describe("frameBodyHtml (정화)", () => {
	it("스크립트·이벤트 속성·iframe·링크 이동은 남지 않는다", () => {
		const out = frameBodyHtml('<section id="a" onclick="x()"><script>alert(1)</script><iframe src="https://e.com"></iframe><a href="javascript:alert(1)">링크</a><img src="https://e.com/x.png" onerror="x()">{{text}}</section>', { text: "<p>본문</p>" });
		expect(out).not.toMatch(/script|onclick|onerror|iframe|href|javascript/i);
		expect(out).toContain('<section id="a">');
		expect(out).toContain("<p>본문</p>");
		expect(out).not.toContain("https://");
	});
	it("글이 속성 자리에 들어가도 빠져나가지 못한다", () => {
		const out = frameBodyHtml('<div title="{{text}}">x</div>', { text: '"><img src=x onerror=alert(1)>' });
		// 속성이 깨져 태그가 생겨도 다시 거르므로 이벤트 속성·바깥 주소는 남지 않는다
		expect(out).not.toMatch(/onerror|src=/i);
	});
	it("인라인 style의 url()은 지운다", () => {
		expect(frameBodyHtml('<div style="color:red;background:url(https://e.com/t)">x</div>', { text: "" })).toBe('<div style="color:red">x</div>');
	});
});

describe("sanitizeFrameCss", () => {
	it("@import·바깥 url()·expression·태그 닫기를 뺀다", () => {
		const out = sanitizeFrameCss('@import url("https://e.com/a.css");\n.a{background:url(https://e.com/t.png);width:expression(alert(1))}</style><script>');
		expect(out).not.toMatch(/@import|https:|expression|<\/?style|<script/i);
		expect(out).toContain("background:none");
	});
	it("data: 그림·글꼴 url()은 남긴다", () => {
		const css = '.a{background:url("data:image/png;base64,AAAA")}@font-face{src:url(data:font/ttf;base64,BBBB)}';
		expect(sanitizeFrameCss(css)).toBe(css);
	});
});

describe("buildFrameSvg", () => {
	it("XHTML foreignObject로 직렬화하고 사용자 CSS·상태 class를 넣는다", () => {
		const svg = buildFrameSvg({ frame: STARTER_FRAME, width: 1080, height: 1080, vars, values: { text: "<p>a &amp; b</p>", speaker: "아리아" }, classes: ["has-bg"] });
		expect(svg.startsWith('<svg xmlns="http://www.w3.org/2000/svg" width="1080" height="1080"')).toBe(true);
		expect(svg).toContain('xmlns="http://www.w3.org/1999/xhtml"');
		expect(svg).toContain('class="card has-speaker has-bg"');
		expect(svg).toContain("--card-size:48px");
		expect(svg).toContain("<header class=\"who\">아리아</header>");
		expect(svg).not.toContain("{{");
		// XML로 다시 읽을 수 있어야 그림으로 그려진다
		const doc = new DOMParser().parseFromString(svg, "image/svg+xml");
		expect(doc.getElementsByTagName("parsererror").length).toBe(0);
	});
	it("닫히지 않은 태그·CSS 변수 값 탈출도 올바른 XML로", () => {
		const svg = buildFrameSvg({ frame: { html: "<div><p>열린 태그<br>{{text}}", css: ".a>b{color:red}" }, width: 1080, height: 1440, vars: { ...vars, font: 'x;}</style><script>' }, values: { text: "t" } });
		expect(new DOMParser().parseFromString(svg, "image/svg+xml").getElementsByTagName("parsererror").length).toBe(0);
		expect(svg).not.toContain("<script");
	});
});
