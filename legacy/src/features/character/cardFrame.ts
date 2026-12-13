// 텍스트 카드 사용자 프레임 (카드 프레임 플러그인): 사용자가 쓴 HTML·CSS로 카드 틀을 만든다.
// 안전하게 그리는 방법
// - HTML은 허용 목록으로 거른다 (sanitizeHtml): 스크립트·이벤트 속성·iframe·폼·링크 이동은 남지 않는다
// - CSS는 @import·바깥 주소 url()·expression 등을 뺀다 (data: 그림·글꼴만)
// - 거른 결과를 SVG <foreignObject>에 담아 "그림"(Image)으로만 그린다. 그림으로 읽힌 SVG는 브라우저가
//   스크립트를 돌리지 않고 바깥 주소도 불러오지 않는다. 앱 화면(DOM)에는 넣지 않는다 (미리보기도 png)
import type { CardFrame_Serialize as CardFrame } from "$ipc/bindings";
import { sanitizeHtml } from "$shared/html/sanitize";

export type { CardFrame };

export const FRAME_LIMITS = { name: 40, html: 20_000, css: 20_000, count: 50 } as const;
/** 카드 디자인 값 `frame:<id>` */
export const FRAME_PREFIX = "frame:";

/** 프레임에 더 허용하는 배치용 태그·속성 (메시지 HTML 허용 목록에 더해) */
const FRAME_TAGS = ["section", "article", "header", "footer", "main", "aside", "nav"] as const;
const FRAME_ATTRS = ["id"] as const;

export const STARTER_FRAME: Pick<CardFrame, "html" | "css"> = {
	html: `<div class="frame">
  {{#speaker}}<header class="who">{{speaker}}</header>{{/speaker}}
  <main class="body">{{text}}</main>
  {{#caption}}<footer class="when">{{caption}}</footer>{{/caption}}
</div>`,
	css: `.frame {
  position: absolute;
  inset: 64px;
  padding: 72px;
  border-radius: 36px;
  background: var(--card-bg);
  box-shadow: 0 16px 48px rgba(0, 0, 0, 0.18);
  display: flex;
  flex-direction: column;
  justify-content: center;
  gap: 24px;
}
.who {
  color: var(--card-accent);
  font-weight: 700;
  font-size: 0.7em;
}
.when {
  color: var(--card-muted);
  font-size: 28px;
}`,
};

const escText = (s: string) => s.replace(/&/g, "&amp;").replace(/</g, "&lt;").replace(/>/g, "&gt;").replace(/"/g, "&quot;").replace(/'/g, "&#39;");

/** 위험한 CSS를 뺀다: @import, 바깥 주소 url(), expression·behavior·-moz-binding·javascript:, 태그를 닫는 `<` */
export function sanitizeFrameCss(css: string): string {
	return css
		.slice(0, FRAME_LIMITS.css)
		.replace(/</g, "")
		.replace(/\/\*[\s\S]*?\*\//g, "")
		.replace(/@import[^;]*;?/gi, "")
		.replace(/url\(\s*(['"]?)([\s\S]*?)\1\s*\)/gi, (m, _q: string, src: string) => (/^data:(image|font)\//i.test(src.trim()) ? m : "none"))
		.replace(/expression\s*\(|behavior\s*:|-moz-binding|javascript:/gi, "");
}

export interface FrameValues {
	/** 본문 HTML (마크다운을 그린 것. 여기서 한 번 더 거른다) */
	text: string;
	speaker?: string;
	caption?: string;
}

/** 자리표시자 채우기: `{{#k}}…{{/k}}`는 값이 있을 때만, `{{^k}}…{{/k}}`는 없을 때만. `{{text}}`는 HTML, 나머지는 글자 */
export function fillFrame(html: string, v: FrameValues): string {
	const has: Record<string, boolean> = { text: !!v.text.trim(), speaker: !!v.speaker?.trim(), caption: !!v.caption?.trim() };
	let out = html.slice(0, FRAME_LIMITS.html);
	// 겹친 구역도 풀리도록 바뀌지 않을 때까지
	for (let i = 0; i < 5; i++) {
		const next = out.replace(/\{\{([#^])\s*(text|speaker|caption)\s*\}\}([\s\S]*?)\{\{\/\s*\2\s*\}\}/g, (_m, kind: string, key: string, inner: string) => ((kind === "#") === has[key] ? inner : ""));
		if (next === out) break;
		out = next;
	}
	return out
		.replace(/\{\{\s*speaker\s*\}\}/g, escText(v.speaker ?? ""))
		.replace(/\{\{\s*caption\s*\}\}/g, escText(v.caption ?? ""))
		.replace(/\{\{\s*text\s*\}\}/g, `<div class="card-text">${v.text}</div>`);
}

/** 채운 뒤 통째로 거른다 (글이 속성 자리에 들어가도 빠져나가지 못하게) */
export function frameBodyHtml(html: string, v: FrameValues): string {
	const clean = sanitizeHtml(fillFrame(html, v), { extraTags: FRAME_TAGS, extraAttrs: FRAME_ATTRS });
	// 그림은 data: 주소만 (바깥 주소로 나가는 요청이 없게)
	const doc = new DOMParser().parseFromString(`<body>${clean}</body>`, "text/html");
	for (const marker of doc.body.querySelectorAll("[data-sc-media]")) marker.replaceWith(marker.textContent ?? "");
	for (const img of doc.body.querySelectorAll("img")) {
		if (!/^data:image\//i.test(img.getAttribute("src")?.trim() ?? "")) img.removeAttribute("src");
		img.removeAttribute("loading");
	}
	return doc.body.innerHTML;
}

export interface FrameVars {
	bg: string;
	text: string;
	muted: string;
	accent: string;
	font: string;
	size: number;
	bold: number;
	lineHeight: number;
	paragraph: number;
	align: string;
	shadow: boolean;
}

/** CSS 값에 넣을 글: 선언을 끝내거나 블록을 닫는 글자는 뺀다 */
const cssValue = (s: string) => s.replace(/[;{}<>\\]/g, "");

export function frameBaseCss(w: number, h: number, v: FrameVars): string {
	return `.sc-card-root{position:relative;width:${w}px;height:${h}px;overflow:hidden;box-sizing:border-box;margin:0;` +
		`--card-width:${w}px;--card-height:${h}px;--card-bg:${cssValue(v.bg)};--card-text:${cssValue(v.text)};--card-muted:${cssValue(v.muted)};--card-accent:${cssValue(v.accent)};` +
		`--card-font:${cssValue(v.font)};--card-size:${v.size}px;--card-bold:${v.bold};--card-line:${v.lineHeight};--card-paragraph:${v.paragraph}em;--card-align:${cssValue(v.align)};` +
		`font-family:var(--card-font);font-size:var(--card-size);font-weight:var(--card-bold);line-height:var(--card-line);color:var(--card-text);text-align:var(--card-align);word-break:keep-all;overflow-wrap:anywhere;` +
		(v.shadow ? "text-shadow:0 0 6px rgba(0,0,0,0.5);" : "") +
		`}.sc-card-root *{box-sizing:border-box}.card{position:relative;width:100%;height:100%}` +
		`.card-text p,.card-text ul,.card-text ol,.card-text blockquote,.card-text pre{margin:0 0 var(--card-paragraph)}.card-text>:last-child{margin-bottom:0}` +
		`.card-text img{display:block;max-width:100%;max-height:${Math.round(h * 0.45)}px;margin:0 auto var(--card-paragraph);border-radius:16px}` +
		`.card-text a,.card-text .html-link,.card-text q{color:var(--card-accent)}.card-text code{font-family:"D2Coding",Consolas,ui-monospace,monospace}`;
}

export interface FrameSvgInput {
	frame: Pick<CardFrame, "html" | "css">;
	width: number;
	height: number;
	vars: FrameVars;
	values: FrameValues;
	/** 함께 넣을 @font-face (data: 주소만) */
	fontCss?: string;
	/** 루트에 붙일 상태 class (has-bg 등) */
	classes?: string[];
}

/** 그림으로 그릴 SVG 글. 읽기 전용 문서에서 만들어 XHTML로 직렬화한다 (그림도 불러오지 않음) */
export function buildFrameSvg(input: FrameSvgInput): string {
	const doc = new DOMParser().parseFromString("<!doctype html><html><body></body></html>", "text/html");
	const root = doc.createElement("div");
	root.className = "sc-card-root";
	const style = doc.createElement("style");
	style.textContent = [input.fontCss ? sanitizeFrameCss(input.fontCss) : "", frameBaseCss(input.width, input.height, input.vars), sanitizeFrameCss(input.frame.css)].join("\n");
	const card = doc.createElement("div");
	const v = input.values;
	card.className = ["card", v.speaker?.trim() ? "has-speaker" : "", v.caption?.trim() ? "has-caption" : "", ...(input.classes ?? [])].filter(Boolean).join(" ");
	card.innerHTML = frameBodyHtml(input.frame.html, v);
	root.append(style, card);
	const xhtml = new XMLSerializer().serializeToString(root);
	return `<svg xmlns="http://www.w3.org/2000/svg" width="${input.width}" height="${input.height}" viewBox="0 0 ${input.width} ${input.height}"><foreignObject x="0" y="0" width="100%" height="100%">${xhtml}</foreignObject></svg>`;
}

export const svgDataUrl = (svg: string) => `data:image/svg+xml;charset=utf-8,${encodeURIComponent(svg)}`;

/** 새 프레임 id */
export const newFrameId = () => (typeof crypto !== "undefined" && "randomUUID" in crypto ? crypto.randomUUID() : `f${Date.now().toString(36)}${Math.random().toString(36).slice(2, 8)}`);
