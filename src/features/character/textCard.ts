// 고른 글을 이미지 카드(png)로. 캔버스에 직접 그린다 (외부 라이브러리 없음).
// 디자인(각주·말풍선·편지·자막·미니멀) × 색 묶음 × 사용자가 고친 색 × 배경(그라데이션·이미지)
import { get } from "svelte/store";
import { _ } from "svelte-i18n";
import { Lexer, type Token, type Tokens } from "marked";
import { drawCover, fillGradient, gradientOf } from "$shared/ui/backgrounds";
import { fontFamilyOf } from "$shared/ui/userFont";
import { fileSrc } from "$shared/ipc/file";
import type { CardBlock } from "./selectionText";
import { renderMarkdown } from "$shared/html/markdown";
import { buildFrameSvg, svgDataUrl, type CardFrame } from "./cardFrame";

const tr = (key: string) => get(_)(key);

export type CardImgRatio = "1:1" | "3:4" | "5:4" | "9:16";
export type CardStyle = "theme" | "paper" | "night" | "light" | "dark";
export type CardFont = "app" | "sans" | "serif" | "mono" | `user:${string}`;
/** 글 정렬. auto = 디자인 기본값 (미니멀·자막은 가운데, 나머지는 왼쪽) */
export type CardAlign = "start" | "left" | "center" | "right";
export type CardDesign = "none" | "footnote" | "bubble" | "letter" | "subtitle" | "minimal";

export const CARD_IMG_RATIO: { value: CardImgRatio; label: string }[] = [
	{ value: "1:1", label: "1:1"},
	{ value: "3:4", label: "3:4"},
	{ value: "5:4", label: "5:4"},
	{ value: "9:16", label: "9:16"},
];

export const CARD_DESIGNS: { value: CardDesign; label: string }[] = [
	{ value: "none", get label() { return tr("chatExtra.cardOptions.designNone"); } },
	{ value: "footnote", get label() { return tr("chatExtra.cardOptions.designFootnote"); } },
	{ value: "bubble", get label() { return tr("chatExtra.cardOptions.designBubble"); } },
	{ value: "letter", get label() { return tr("chatExtra.cardOptions.designLetter"); } },
	{ value: "subtitle", get label() { return tr("chatExtra.cardOptions.designSubtitle"); } },
	{ value: "minimal", get label() { return tr("chatExtra.cardOptions.designMinimal"); } },
];
export const CARD_STYLES: { value: CardStyle; label: string }[] = [
	{ value: "theme", get label() { return tr("chatExtra.cardOptions.styleTheme"); } },
	{ value: "paper", get label() { return tr("chatExtra.cardOptions.stylePaper"); } },
	{ value: "night", get label() { return tr("chatExtra.cardOptions.styleNight"); } },
	{ value: "light", get label() { return tr("chatExtra.cardOptions.styleLight"); } },
	{ value: "dark", get label() { return tr("chatExtra.cardOptions.styleDark"); } },
];
export const CARD_FONTS: { value: CardFont; label: string }[] = [
	{ value: "app", get label() { return tr("chatExtra.cardOptions.fontApp"); } },
	{ value: "sans", get label() { return tr("chatExtra.cardOptions.fontSans"); } },
	{ value: "serif", get label() { return tr("chatExtra.cardOptions.fontSerif"); } },
	{ value: "mono", get label() { return tr("chatExtra.cardOptions.fontMono"); } },
];
/** 0 = 글 길이에 맞춰 자동 */
export const CARD_SIZES: { value: string; label: string }[] = [
	{ value: "0", get label() { return tr("chatExtra.cardOptions.sizeAuto"); } },
	{ value: "32", get label() { return tr("chatExtra.cardOptions.sizeSm"); } },
	{ value: "40", get label() { return tr("chatExtra.cardOptions.sizeMd"); } },
	{ value: "48", get label() { return tr("chatExtra.cardOptions.sizeLg"); } },
	{ value: "60", get label() { return tr("chatExtra.cardOptions.sizeXl"); } },
];

export interface CardColors {
	bg: string;
	text: string;
	muted: string;
	accent: string;
}

export interface CardInput {
	text: string;
	/** 발췌한 본문 블록(텍스트·이미지 에셋 순서 보존) */
	blocks?: CardBlock[];
	/** 발췌 범위에 포함된 이미지 에셋을 카드에 함께 그릴지 (기본 true) */
	includeImages?: boolean;
	/** 말한 사람 (넣지 않으면 없음) */
	speaker?: string;
	/** 작은 글씨 (답변 시간 등) */
	caption?: string;
	/** 이미지 비율 */
	imgRatio: CardImgRatio;
	/** 디자인 */
	design: CardDesign;
	style: CardStyle;
	/** 사용자가 고친 색 (빈 값은 색 묶음 그대로) */
	colors?: Partial<CardColors>;
	txtShadow?: boolean;
	font: CardFont;
	bold: number;
	/** 글 정렬 (없으면 디자인 기본) */
	align: CardAlign;
	/** 줄 간격 배수 */
	lineSpacing?: number;
	/** 문단 뒤 여백 배수 (글자 크기 기준) */
	paragraphSpacing?: number;
	/** 글자 크기(px), 0이면 자동 */
	size: number;
	/** 배경: null / "preset:<id>" / 이미지 경로 */
	background: string | null;
	/** 이미지·그라데이션 배경 위에 어두운 가림막 */
	backgroundOverlay?: boolean;
	/** 사용자 프레임 (카드 프레임 플러그인). 있으면 디자인 대신 이 HTML·CSS로 그린다 */
	frame?: Pick<CardFrame, "html" | "css"> | null;
}

const W = 1080;

function cssVar(name: string, fallback: string) {
	const v = getComputedStyle(document.documentElement).getPropertyValue(name).trim();
	return v || fallback;
}

/** 색 묶음의 기본 색 (색 고르기 칸의 시작 값) */
export function palette(style: CardStyle): CardColors {
	switch (style) {
		case "paper":
			return { bg: "#f6f1e7", text: "#2b2620", muted: "#8a7f70", accent: "#b0643a" };
		case "night":
			return { bg: "#14161c", text: "#e9eaf0", muted: "#8b90a0", accent: "#8ab4ff" };
		case "light":
			return { bg: "#ffffff", text: "#1a1a1a", muted: "#6b6b6b", accent: cssVar("--accent", "#5b6cff") };
		case "dark":
			return { bg: "#101010", text: "#f2f2f2", muted: "#9a9a9a", accent: cssVar("--accent", "#8ab4ff") };
		default:
			return { bg: cssVar("--surface", "#ffffff"), text: cssVar("--text", "#1a1a1a"), muted: cssVar("--text-muted", "#666666"), accent: cssVar("--accent", "#5b6cff") };
	}
}

function fontFamily(font: CardFont) {
	if (font.startsWith("user:")) {
		return `"${fontFamilyOf(font.slice(5))}", "Pretendard", system-ui, sans-serif`;
	}
	switch (font) {
		case "sans":
			return `"Pretendard", "Noto Sans KR", "Malgun Gothic", system-ui, sans-serif`;
		case "serif":
			return `"Noto Serif KR", "Nanum Myeongjo", "Batang", Georgia, serif`;
		case "mono":
			return `"D2Coding", "Consolas", ui-monospace, monospace`;
		default:
			return cssVar("--font-sans", "system-ui, sans-serif");
	}
}

/** 폭에 맞춰 줄을 나눈다. 띄어쓰기가 있으면 낱말 단위, 너무 긴 낱말(한 덩어리 글)은 글자 단위 */
export function wrapLines(ctx: Pick<CanvasRenderingContext2D, "measureText">, text: string, maxWidth: number): string[] {
	const out: string[] = [];
	for (const para of text.replace(/\r/g, "").split("\n")) {
		if (!para.trim()) {
			out.push("");
			continue;
		}
		let line = "";
		for (const word of para.split(/(\s+)/)) {
			if (!word) continue;
			const tryLine = line + word;
			if (ctx.measureText(tryLine).width <= maxWidth) {
				line = tryLine;
				continue;
			}
			if (line.trim()) out.push(line.trimEnd());
			line = word.trimStart();
			while (ctx.measureText(line).width > maxWidth) {
				let cut = line.length - 1;
				while (cut > 1 && ctx.measureText(line.slice(0, cut)).width > maxWidth) cut--;
				out.push(line.slice(0, cut));
				line = line.slice(cut);
			}
		}
		if (line.trim()) out.push(line.trimEnd());
	}
	while (out.length && !out[out.length - 1]) out.pop();
	return out;
}

type RichStyle = { bold?: boolean; italic?: boolean; code?: boolean; strike?: boolean; link?: boolean };
type RichRun = { text: string; style: RichStyle };
type RichLine = { runs: RichRun[]; paragraphAfter?: boolean; placeholder?: boolean };
const sameStyle = (a: RichStyle, b: RichStyle) => a.bold === b.bold && a.italic === b.italic && a.code === b.code && a.strike === b.strike && a.link === b.link;

function addRichText(lines: RichLine[], text: string, style: RichStyle = {}) {
	const parts = text.replace(/\r/g, "").split("\n");
	for (let i = 0; i < parts.length; i++) {
		const part = parts[i];
		if (part) {
			const line = lines[lines.length - 1] ?? (lines[lines.length - 1] = { runs: [] });
			line.placeholder = false;
			const prev = line.runs[line.runs.length - 1];
			if (prev && sameStyle(prev.style, style)) prev.text += part;
			else line.runs.push({ text: part, style: { ...style } });
		}
		if (i < parts.length - 1) lines.push({ runs: [] });
	}
}

function addInlineTokens(lines: RichLine[], tokens: Token[], style: RichStyle = {}) {
	for (const token of tokens) {
		const nested = "tokens" in token && Array.isArray(token.tokens) ? token.tokens : null;
		switch (token.type) {
			case "strong":
				addInlineTokens(lines, token.tokens ?? [], { ...style, bold: true });
				break;
			case "em":
				addInlineTokens(lines, token.tokens ?? [], { ...style, italic: true });
				break;
			case "del":
				addInlineTokens(lines, token.tokens ?? [], { ...style, strike: true });
				break;
			case "codespan":
				addRichText(lines, token.text, { ...style, code: true });
				break;
			case "link":
				addInlineTokens(lines, token.tokens ?? [], { ...style, link: true });
				break;
			case "image":
				addInlineTokens(lines, token.tokens ?? [], style);
				break;
			case "br":
				// 선택 텍스트는 원래 문단 블록 경계도 한 개의 줄바꿈으로 전달한다.
				// 카드에서는 이 경계에 문단 간격을 적용해 줄 간격과 구분한다.
				if (lines.at(-1)?.runs.length) lines[lines.length - 1].paragraphAfter = true;
				lines.push({ runs: [] });
				break;
			case "text":
				if (nested) addInlineTokens(lines, nested, style);
				else addRichText(lines, token.text, style);
				break;
			case "escape":
				addRichText(lines, token.text, style);
				break;
			case "html":
				addRichText(lines, token.text.replace(/<[^>]*>/g, ""), style);
				break;
			default: {
				const value = "text" in token && typeof token.text === "string" ? token.text : "";
				if (nested) addInlineTokens(lines, nested, style);
				else if (value) addRichText(lines, value, style);
			}
		}
	}
}

function addBlockTokens(lines: RichLine[], tokens: Token[], quote = false) {
	const startBlock = () => {
		if (lines.at(-1)?.runs.length) lines.push({ runs: [], placeholder: true });
	};
	const endParagraph = () => {
		for (let i = lines.length - 1; i >= 0; i--) {
			if (lines[i].runs.length) {
				lines[i].paragraphAfter = true;
				return;
			}
		}
	};
	for (const token of tokens) {
		switch (token.type) {
			case "space":
				endParagraph();
				break;
			case "paragraph":
			case "heading":
				startBlock();
				if (quote) addRichText(lines, "▏ ", { italic: true });
				addInlineTokens(lines, token.tokens ?? [], token.type === "heading" ? { bold: true } : quote ? { italic: true } : {});
				endParagraph();
				break;
			case "code":
				startBlock();
				addRichText(lines, token.text, { code: true });
				endParagraph();
				break;
			case "list":
				startBlock();
				for (let i = 0; i < token.items.length; i++) {
					startBlock();
					const item = token.items[i];
					addRichText(lines, token.ordered ? `${Number(token.start || 1) + i}. ` : "• ");
					addInlineTokens(lines, Lexer.lexInline(item.text, { gfm: true, breaks: true }));
					if (i < token.items.length - 1 && lines.at(-1)?.runs.length) lines.push({ runs: [], placeholder: true });
				}
				endParagraph();
				break;
			case "blockquote":
				startBlock();
				addBlockTokens(lines, token.tokens ?? [], true);
				endParagraph();
				break;
			case "table": {
				startBlock();
				const table = token as Tokens.Table;
				const rows = [table.header, ...table.rows];
				for (let r = 0; r < rows.length; r++) {
					startBlock();
					const row = rows[r];
					row.forEach((cell: Tokens.TableCell, i: number) => {
						if (i) addRichText(lines, "  |  ");
						addInlineTokens(lines, cell.tokens ?? [], cell.header ? { bold: true } : {});
					});
				}
				endParagraph();
				break;
			}
			case "hr":
				startBlock();
				addRichText(lines, "────────");
				endParagraph();
				break;
			case "html":
				startBlock();
				addRichText(lines, token.text.replace(/<[^>]*>/g, ""));
				endParagraph();
				break;
			default:
				startBlock();
				if ("tokens" in token && Array.isArray(token.tokens)) addInlineTokens(lines, token.tokens);
				else if ("text" in token && typeof token.text === "string") addRichText(lines, token.text);
				endParagraph();
		}
	}
}

function markdownLines(text: string): RichLine[] {
	if (!text.trim()) return [];
	const lines: RichLine[] = [{ runs: [] }];
	try {
		addBlockTokens(lines, Lexer.lex(text, { gfm: true, breaks: true }));
	} catch {
		addRichText(lines, text);
	}
	while (lines.length && (!lines[lines.length - 1].runs.length || lines[lines.length - 1].placeholder)) lines.pop();
	const last = lines.at(-1);
	if (last) last.paragraphAfter = false;
	return lines;
}

const codeFamily = '"D2Coding", "Consolas", ui-monospace, monospace';
function runFont(style: RichStyle, size: number, bold: number, family: string) {
	const weight = style.bold ? Math.min(900, Math.max(700, bold + 200)) : bold;
	return `${style.italic ? "italic " : ""}${weight} ${size}px ${style.code ? codeFamily : family}`;
}
function richWidth(ctx: CanvasRenderingContext2D, line: RichLine, size: number, bold: number, family: string) {
	return line.runs.reduce((sum, run) => {
		ctx.font = runFont(run.style, size, bold, family);
		return sum + ctx.measureText(run.text).width;
	}, 0);
}

function wrapMarkdown(ctx: CanvasRenderingContext2D, source: RichLine[], maxWidth: number, size: number, bold: number, family: string): RichLine[] {
	const out: RichLine[] = [];
	for (const sourceLine of source) {
		if (sourceLine.placeholder) continue;
		let line: RichLine = { runs: [] };
		const append = (text: string, style: RichStyle) => {
			if (!text) return;
			const prev = line.runs.at(-1);
			if (prev && sameStyle(prev.style, style)) prev.text += text;
			else line.runs.push({ text, style: { ...style } });
		};
		const pushLine = () => {
			out.push(line);
			line = { runs: [] };
		};
		for (const run of sourceLine.runs) {
			for (const part of run.text.split(/(\s+)/u).filter(Boolean)) {
				const whitespace = /^\s+$/u.test(part);
				if (whitespace && !line.runs.length) continue;
				append(part, run.style);
				if (richWidth(ctx, line, size, bold, family) <= maxWidth) continue;
				const candidate = line.runs.map((r) => r.text).join("");
				const oldText = candidate.slice(0, candidate.length - part.length);
				const last = line.runs.at(-1);
				if (last && last.text === part) line.runs.pop();
				else if (last) last.text = last.text.slice(0, -part.length);
				if (oldText.trim()) pushLine();
				if (whitespace) continue;
				const chars = Array.from(part);
				for (const ch of chars) {
					append(ch, run.style);
					if (richWidth(ctx, line, size, bold, family) > maxWidth && line.runs.length > 1 || (richWidth(ctx, line, size, bold, family) > maxWidth && line.runs[0]?.text.length > 1)) {
						const lastRun = line.runs.at(-1)!;
						lastRun.text = lastRun.text.slice(0, -1);
						if (!lastRun.text) line.runs.pop();
						pushLine();
						append(ch, run.style);
					}
				}
			}
		}
		line.paragraphAfter = sourceLine.paragraphAfter;
		out.push(line);
	}
	return out;
}

function drawRichLine(ctx: CanvasRenderingContext2D, line: RichLine, x: number, baseline: number, size: number, bold: number, family: string, align: CanvasTextAlign, color: string, accent: string) {
	const total = richWidth(ctx, line, size, bold, family);
	let cx = align === "center" ? x - total / 2 : align === "right" || align === "end" ? x - total : x;
	const oldAlign = ctx.textAlign;
	ctx.textAlign = "left";
	for (const run of line.runs) {
		ctx.font = runFont(run.style, size, bold, family);
		const width = ctx.measureText(run.text).width;
		if (run.style.code) {
			ctx.fillStyle = withAlpha(accent, 0.16);
			ctx.fillRect(cx - 3, baseline - size * 0.82, width + 6, size * 1.08);
		}
		ctx.fillStyle = run.style.link ? accent : color;
		ctx.fillText(run.text, cx, baseline);
		if (run.style.link || run.style.strike) {
			ctx.strokeStyle = run.style.link ? accent : color;
			ctx.lineWidth = Math.max(1, size / 24);
			ctx.beginPath();
			const y = baseline + (run.style.strike ? -size * 0.32 : size * 0.12);
			ctx.moveTo(cx, y);
			ctx.lineTo(cx + width, y);
			ctx.stroke();
		}
		cx += width;
	}
	ctx.textAlign = oldAlign;
}

const imageCache = new Map<string, Promise<HTMLImageElement | null>>();
function resolveImageUrl(pathOrUrl: string): string | null {
	if (/^(https?:|asset:|data:|blob:|\/)/i.test(pathOrUrl)) return pathOrUrl;
	return fileSrc(pathOrUrl);
}
function loadImage(path: string): Promise<HTMLImageElement | null> {
	let p = imageCache.get(path);
	if (!p) {
		p = new Promise((resolve) => {
			const src = resolveImageUrl(path);
			if (!src) return resolve(null);
			const img = new Image();
			img.crossOrigin = "anonymous";
			img.onload = () => resolve(img);
			img.onerror = () => resolve(null);
			img.src = src;
		});
		imageCache.set(path, p);
	}
	return p;
}

type FlowItem =
	| { kind: "line"; line: RichLine }
	| { kind: "image"; img: HTMLImageElement; w: number; h: number; gapAfter: number };

function drawFlow(
	ctx: CanvasRenderingContext2D,
	items: FlowItem[],
	startY: number,
	left: number,
	right: number,
	anchorX: number,
	lh: number,
	paragraphGap: number,
	size: number,
	bold: number,
	family: string,
	align: CanvasTextAlign,
	fg: string,
	accent: string,
): number {
	let y = startY;
	for (const item of items) {
		if (item.kind === "line") {
			y += lh;
			drawRichLine(ctx, item.line, anchorX, y - (lh - size) / 2, size, bold, family, align, fg, accent);
			if (item.line.paragraphAfter) y += paragraphGap;
		} else {
			const imgX = Math.round((left + right - item.w) / 2);
			ctx.save();
			ctx.shadowBlur = 0;
			ctx.shadowColor = "transparent";
			roundRect(ctx, imgX, y, item.w, item.h, 16);
			ctx.clip();
			ctx.drawImage(item.img, imgX, y, item.w, item.h);
			ctx.restore();
			y += item.h + item.gapAfter;
		}
	}
	return y;
}

function roundRect(ctx: CanvasRenderingContext2D, x: number, y: number, w: number, h: number, r: number) {
	ctx.beginPath();
	ctx.moveTo(x + r, y);
	ctx.arcTo(x + w, y, x + w, y + h, r);
	ctx.arcTo(x + w, y + h, x, y + h, r);
	ctx.arcTo(x, y + h, x, y, r);
	ctx.arcTo(x, y, x + w, y, r);
	ctx.closePath();
}

function withAlpha(hex: string, a: number) {
	const m = /^#([0-9a-f]{6})$/i.exec(hex.trim());
	if (!m) return hex;
	const n = parseInt(m[1], 16);
	return `rgba(${(n >> 16) & 255}, ${(n >> 8) & 255}, ${n & 255}, ${a})`;
}

function cardHeight(ratio: CardImgRatio): number {
	switch (ratio) {
		case "3:4":
			return Math.round((W * 4) / 3);
		case "5:4":
			return Math.round((W * 4) / 5);
		case "9:16":
			return Math.round((W * 16) / 9);
		default:
			return W;
	}
}

/** 불러온 그림 → data: 주소 (SVG 그림 안에서는 바깥 주소를 못 불러오므로) */
function imageDataUrl(img: HTMLImageElement, maxSide = 1080): string | null {
	try {
		const k = Math.min(1, maxSide / Math.max(img.naturalWidth, img.naturalHeight));
		const cv = document.createElement("canvas");
		cv.width = Math.max(1, Math.round(img.naturalWidth * k));
		cv.height = Math.max(1, Math.round(img.naturalHeight * k));
		cv.getContext("2d")!.drawImage(img, 0, 0, cv.width, cv.height);
		return cv.toDataURL("image/png");
	} catch {
		return null;
	}
}

const fontDataCache = new Map<string, Promise<string>>();
/** 올린 글꼴을 SVG 그림 안에서 쓰도록 data: 주소 @font-face로 (못 읽으면 빈 글 → 시스템 글꼴) */
function userFontFace(path: string): Promise<string> {
	let p = fontDataCache.get(path);
	if (!p) {
		p = (async () => {
			const src = fileSrc(path);
			if (!src) return "";
			const blob = await (await fetch(src)).blob();
			const data = await new Promise<string>((res, rej) => {
				const r = new FileReader();
				r.onload = () => res(String(r.result));
				r.onerror = () => rej(r.error);
				r.readAsDataURL(blob);
			});
			// 글꼴 파일의 MIME이 비어 있어도 data:font/로 읽히게
			const fixed = data.replace(/^data:[^;,]*/, "data:font/ttf");
			return `@font-face{font-family:"${fontFamilyOf(path)}";src:url("${fixed}")}`;
		})().catch(() => "");
		fontDataCache.set(path, p);
	}
	return p;
}

/** 사용자 프레임으로 그린 캔버스: 바탕(색·그라데이션·그림)은 캔버스에, 그 위에 프레임을 SVG 그림으로 얹는다 */
async function renderFrameCard(input: CardInput, frame: Pick<CardFrame, "html" | "css">): Promise<HTMLCanvasElement> {
	const c: CardColors = { ...palette(input.style), ...Object.fromEntries(Object.entries(input.colors ?? {}).filter(([, v]) => v)) };
	const H = cardHeight(input.imgRatio);
	const text = input.text.trim().slice(0, 2000);
	const gradient = gradientOf(input.background);
	const bgImage = !gradient && input.background ? await loadImage(input.background) : null;
	const hasBg = !!(gradient || bgImage);

	// 본문: 글은 마크다운 → HTML(태그는 글자로), 그림 블록은 data: 주소 <img>
	const rawBlocks: CardBlock[] = input.blocks?.length ? input.blocks : text ? [{ kind: "text", text }] : [];
	const parts = await Promise.all(
		rawBlocks.map(async (b) => {
			if (b.kind === "text") {
				const t = b.text.trim().slice(0, 2000);
				return t ? renderMarkdown(t) : "";
			}
			if (input.includeImages === false) return "";
			const img = await loadImage(b.src);
			const data = img?.naturalWidth ? imageDataUrl(img) : null;
			return data ? `<img src="${data}" alt="">` : "";
		}),
	);
	const length = rawBlocks.reduce((n, b) => n + (b.kind === "text" ? b.text.length : 0), 0);
	const size = input.size > 0 ? input.size : length > 600 ? 34 : length > 250 ? 40 : 48;
	const fontCss = input.font.startsWith("user:") ? await userFontFace(input.font.slice(5)) : "";
	const svg = buildFrameSvg({
		frame,
		width: W,
		height: H,
		values: { text: parts.join(""), speaker: input.speaker, caption: input.caption },
		vars: {
			bg: c.bg,
			text: c.text,
			muted: c.muted,
			accent: c.accent,
			font: fontFamily(input.font),
			size,
			bold: input.bold,
			lineHeight: input.lineSpacing ?? 1.6,
			paragraph: input.paragraphSpacing ?? 0.8,
			align: input.align === "start" ? "left" : input.align,
			shadow: !!input.txtShadow,
		},
		fontCss,
		classes: [hasBg ? "has-bg" : "", `ratio-${input.imgRatio.replace(":", "-")}`],
	});

	const canvas = document.createElement("canvas");
	canvas.width = W;
	canvas.height = H;
	const ctx = canvas.getContext("2d")!;
	if (gradient) fillGradient(ctx, gradient, W, H);
	else if (bgImage) drawCover(ctx, bgImage, W, H);
	else {
		ctx.fillStyle = c.bg;
		ctx.fillRect(0, 0, W, H);
	}
	if (input.backgroundOverlay && hasBg) {
		ctx.fillStyle = "rgba(0, 0, 0, 0.32)";
		ctx.fillRect(0, 0, W, H);
	}
	const img = await new Promise<HTMLImageElement | null>((resolve) => {
		const el = new Image();
		el.onload = () => resolve(el);
		el.onerror = () => resolve(null);
		el.src = svgDataUrl(svg);
	});
	if (img) ctx.drawImage(img, 0, 0, W, H);
	else {
		// 그림으로 못 읽은 프레임 (닫히지 않은 태그 등): 카드 위에 알림만
		ctx.fillStyle = c.text;
		ctx.font = `600 36px ${fontFamily("app")}`;
		ctx.textAlign = "center";
		ctx.fillText(tr("textCard.frameRenderFailed"), W / 2, H / 2);
	}
	return canvas;
}

/** 카드를 그린 캔버스 */
export async function renderCard(input: CardInput): Promise<HTMLCanvasElement> {
	if (input.frame) return renderFrameCard(input, input.frame);
	const c: CardColors = { ...palette(input.style), ...Object.fromEntries(Object.entries(input.colors ?? {}).filter(([, v]) => v)) };
	const family = fontFamily(input.font);
	if (input.font.startsWith("user:") && typeof document !== "undefined" && document.fonts?.load) {
		await document.fonts.load(`${input.bold || 500} 48px "${fontFamilyOf(input.font.slice(5))}"`).catch(() => {});
	}
	const bold = input.bold;
	const text = input.text.trim().slice(0, 2000);
	const design = input.design;
	const auto = text.length > 600 ? 34 : text.length > 250 ? 40 : design === "minimal" ? 54 : 48;
	const gradient = gradientOf(input.background);
	const bgImage = !gradient && input.background ? await loadImage(input.background) : null;
	const hasBg = !!(gradient || bgImage);

	// 디자인별 판(글이 놓이는 곳) 여백
	const inset = design === "subtitle" || design === "none" ? 0 : hasBg || design === "bubble" || design === "letter" ? 72 : 0;
	const pad = design === "subtitle" ? 80 : design === "minimal" || design === "none" ? 110 : 84;
	const textW = W - inset * 2 - pad * 2;
	// 정렬: 직접 고르지 않으면 미니멀·자막만 가운데 ("없음"은 왼쪽)
	const align: CanvasTextAlign = input.align ?? "start";
	/** 글을 놓을 x: 왼쪽·가운데·오른쪽 기준점 (양옆 여백 l, r) */
	const anchor = (l: number, r: number) => (align === "center" ? (l + r) / 2 : align === "right" ? r : l);
	const captionH = input.caption ? 70 : 0;
	const tailH = design === "bubble" ? 60 : 0;
	const measure = document.createElement("canvas").getContext("2d")!;

	// 3:4 세로 카드로 고정: 글이 넘치면 글자를 줄여 맞춘다
	const H = cardHeight(input.imgRatio);

	// 발췌 블록(텍스트 + 이미지 에셋) 준비
	const rawBlocks: CardBlock[] = input.blocks?.length ? input.blocks : text ? [{ kind: "text", text }] : [];
	const loadedBlocks = await Promise.all(
		rawBlocks.map(async (b) => {
			if (b.kind === "text") {
				const t = b.text.trim().slice(0, 2000);
				return t ? ({ kind: "text" as const, lines: markdownLines(t) }) : null;
			}
			if (input.includeImages === false) return null;
			const img = await loadImage(b.src);
			if (!img || !img.naturalWidth || !img.naturalHeight) return null;
			return { kind: "image" as const, img };
		}),
	);
	const parsedBlocks = loadedBlocks.filter((b): b is NonNullable<typeof b> => b !== null);
	const imgCount = parsedBlocks.filter((b) => b.kind === "image").length;
	const baseImgMaxH = imgCount > 0 ? Math.round((H * (imgCount === 1 ? 0.44 : 0.56)) / imgCount) : 0;

	let size = input.size > 0 ? input.size : auto;
	let imgScale = 1;
	let lh = 0;
	let paragraphGap = 0;
	let bodyH = 0;
	let flow: FlowItem[] = [];
	let speakerH = 0;
	let panelH = 0;
	for (;;) {
		lh = Math.round(size * (input.lineSpacing ?? (design === "letter" ? 1.9 : 1.6)));
		paragraphGap = Math.round(size * (input.paragraphSpacing ?? 0.8));
		measure.font = `${bold} ${size}px ${family}`;
		flow = [];
		const imgMaxH = Math.max(120, Math.round(baseImgMaxH * imgScale));
		const imgGap = Math.max(16, paragraphGap);
		for (let bi = 0; bi < parsedBlocks.length; bi++) {
			const blk = parsedBlocks[bi];
			const isLast = bi === parsedBlocks.length - 1;
			if (blk.kind === "text") {
				const wrapped = wrapMarkdown(measure, blk.lines, textW, size, bold, family);
				if (wrapped.length && !isLast) wrapped[wrapped.length - 1].paragraphAfter = true;
				for (const line of wrapped) flow.push({ kind: "line", line });
			} else {
				const ratio = Math.min(textW / blk.img.naturalWidth, imgMaxH / blk.img.naturalHeight);
				const w = Math.max(1, Math.round(blk.img.naturalWidth * ratio));
				const h = Math.max(1, Math.round(blk.img.naturalHeight * ratio));
				flow.push({ kind: "image", img: blk.img, w, h, gapAfter: isLast ? 0 : imgGap });
			}
		}
		speakerH = input.speaker ? Math.round(size * 1.5) : 0;
		bodyH = flow.reduce((height, item) => height + (item.kind === "line" ? lh + (item.line.paragraphAfter ? paragraphGap : 0) : item.h + item.gapAfter), 0);
		panelH = pad * 2 + bodyH + speakerH + captionH + (design === "footnote" ? 30 : 0);
		const need = panelH + inset * 2 + tailH + (design === "bubble" && input.speaker ? speakerH : 0);
		if (need <= H || (size <= 18 && (imgCount === 0 || imgScale <= 0.45))) break;
		if (size > 18) size -= 2;
		if (imgCount > 0 && imgScale > 0.45) imgScale *= 0.9;
	}
	const canvas = document.createElement("canvas");
	canvas.width = W;
	canvas.height = H;
	const ctx = canvas.getContext("2d")!;

	// 바탕
	if (gradient) fillGradient(ctx, gradient, W, H);
	else if (bgImage) drawCover(ctx, bgImage, W, H);
	else {
		ctx.fillStyle = c.bg;
		ctx.fillRect(0, 0, W, H);
	}
	if (input.backgroundOverlay && hasBg) {
		ctx.fillStyle = "rgba(0, 0, 0, 0.32)";
		ctx.fillRect(0, 0, W, H);
	}

	// 텍스트 설정
	ctx.textAlign = align;
	ctx.lineWidth = 1;
	
	if (input.txtShadow) {
		ctx.shadowColor = "rgba(0,0,0,0.5)";
		ctx.shadowBlur = 6;
	}
	
	// 디자인별 추가 설정
	if (design === "none") {
		// 장식 없음: 배경을 살리고 글만 (배경이 있으면 흰 글씨 + 그림자). 정렬은 왼쪽이 기본
	
		const nx = anchor(pad, W - pad);
		let y = Math.round((H - (bodyH + speakerH + captionH)) / 2);
		const fg = input.colors?.text || (hasBg ? "#ffffff" : c.text);
		
		if (input.speaker) {
			ctx.fillStyle = input.colors?.accent || (hasBg ? "#ffffff" : c.accent);
			ctx.font = `700 ${Math.round(size * 0.66)}px ${family}`;
			ctx.fillText(input.speaker, nx, y + size * 0.66);
			y += speakerH;
		}
		ctx.fillStyle = fg;
		y = drawFlow(ctx, flow, y, pad, W - pad, nx, lh, paragraphGap, size, bold, family, align, fg, input.colors?.accent || c.accent);
		if (input.caption) {
			ctx.font = `400 28px ${family}`;
			ctx.fillStyle = hasBg ? "rgba(255,255,255,0.8)" : c.muted;
			ctx.fillText(input.caption, nx, y + 56);
		}
		ctx.shadowBlur = 0;
		return canvas;
	}

	if (design === "subtitle") {
		// 아래쪽 어두운 띠 위에 흰 글씨 (가운데)
		const bandH = Math.min(H, bodyH + speakerH + captionH + pad * 2);
		const grad = ctx.createLinearGradient(0, H - bandH - 80, 0, H);
		grad.addColorStop(0, "rgba(0,0,0,0)");
		grad.addColorStop(0.35, "rgba(0,0,0,0.55)");
		grad.addColorStop(1, "rgba(0,0,0,0.8)");
		ctx.fillStyle = grad;
		ctx.fillRect(0, H - bandH - 80, W, bandH + 80);
		let y = H - bandH + pad * 0.6;
		const sx = anchor(pad, W - pad);
		if (input.speaker) {
			ctx.fillStyle = input.colors?.accent || "#eee";
			ctx.font = `700 ${Math.round(size * 0.62)}px ${family}`;
			ctx.fillText(input.speaker, sx, y + size * 0.6);
			y += speakerH;
		}
		ctx.shadowColor = "rgba(0,0,0,0.8)";
		ctx.shadowBlur = 8;
		y = drawFlow(ctx, flow, y, pad, W - pad, sx, lh, paragraphGap, size, bold, family, align, input.colors?.text || "#ffffff", input.colors?.accent || c.accent);
		ctx.shadowBlur = 0;
		if (input.caption) {
			ctx.fillStyle = "rgba(255,255,255,0.7)";
			ctx.font = `400 26px ${family}`;
			ctx.fillText(input.caption, sx, y + 50);
		}
		return canvas;
	}

	// 판 위치
	const px = inset;
	const pw = W - inset * 2;
	let py = Math.round((H - panelH - tailH - (design === "bubble" ? speakerH : 0)) / 2);
	if (design === "bubble" && input.speaker) {
		// 말한 사람은 말풍선 위 바깥에
		ctx.textAlign = "left";
		ctx.fillStyle = hasBg ? "#ffffff" : c.accent;
		ctx.font = `700 ${Math.round(size * 0.7)}px ${family}`;
		ctx.fillText(input.speaker, px + 20, py + size * 0.7);
		ctx.shadowBlur = 0;
		py += speakerH;
	}
	const ph = panelH;

	if (design === "bubble" || design === "letter" || hasBg) {
		ctx.save();
		ctx.shadowColor = "rgba(0,0,0,0.18)";
		ctx.shadowBlur = 40;
		ctx.globalAlpha = hasBg && design !== "letter" ? 0.9 : 1;
		ctx.fillStyle = c.bg;
		roundRect(ctx, px, py, pw, ph, design === "letter" ? 12 : 40);
		ctx.fill();
		if (design === "bubble") {
			// 꼬리
			ctx.beginPath();
			ctx.moveTo(px + 90, py + ph - 2);
			ctx.lineTo(px + 70, py + ph + tailH);
			ctx.lineTo(px + 160, py + ph - 2);
			ctx.closePath();
			ctx.fill();
		}
		ctx.restore();
	}

	// 디자인별 장식
	if (design === "footnote") {
		ctx.fillStyle = c.accent;
		ctx.fillRect(px + pad - 40, py + pad, 8, ph - pad * 2);
		ctx.globalAlpha = 0.18;
		ctx.textAlign = "left";
		ctx.font = `700 220px Georgia, serif`;
		ctx.fillText("“", px + pw - pad - 120, py + pad + 150);
		ctx.globalAlpha = 1;
	}
	if (design === "letter") {
		ctx.strokeStyle = withAlpha(c.muted, 0.25);
		ctx.lineWidth = 2;
		for (let ly = py + pad + lh; ly < py + ph - pad + 4; ly += lh) {
			ctx.beginPath();
			ctx.moveTo(px + pad, ly + 8);
			ctx.lineTo(px + pw - pad, ly + 8);
			ctx.stroke();
		}
	}

	ctx.textAlign = align;
	const tx = anchor(px + pad, px + pw - pad);
	let y = py + pad + (design === "footnote" ? 30 : 0);
	if (input.speaker && design === "footnote") {
		ctx.fillStyle = c.accent;
		ctx.font = `700 ${Math.round(size * 0.7)}px ${family}`;
		ctx.fillText(input.speaker, tx, y + size * 0.7);
		y += speakerH;
	}
	ctx.fillStyle = c.text;
	y = drawFlow(ctx, flow, y, px + pad, px + pw - pad, tx, lh, paragraphGap, size, bold, family, align, c.text, input.colors?.accent || c.accent);
	// 편지·미니멀: 이름은 글 아래 서명처럼
	if (input.speaker && (design === "letter" || design === "minimal")) {
		y += Math.round(size * 1.3);
		ctx.fillStyle = design === "letter" ? c.text : c.accent;
		ctx.font = `${design === "letter" ? "italic 500" : "700"} ${Math.round(size * 0.66)}px ${family}`;
		ctx.textAlign = design === "letter" ? "right" : align;
		ctx.fillText(`— ${input.speaker}`, design === "letter" ? px + pw - pad : tx, y);
		ctx.textAlign = align;
	}
	if (input.caption) {
		ctx.fillStyle = c.muted;
		ctx.font = `400 28px ${family}`;
		if (design === "letter") {
			ctx.textAlign = "right";
			ctx.fillText(input.caption, px + pw - pad, py + pad - 20);
		} else {
			ctx.fillText(input.caption, tx, py + ph - pad + 20);
		}
	}
	return canvas;
}

export async function cardBlob(canvas: HTMLCanvasElement): Promise<Blob> {
	return new Promise((resolve, reject) => canvas.toBlob((b) => (b ? resolve(b) : reject(new Error(tr("chatExtra.cardOptions.cannotRender")))), "image/png"));
}

export async function blobBase64(blob: Blob): Promise<string> {
	const buf = new Uint8Array(await blob.arrayBuffer());
	let s = "";
	for (let i = 0; i < buf.length; i += 0x8000) s += String.fromCharCode(...buf.subarray(i, i + 0x8000));
	return btoa(s);
}

// ---- 숨길 말·대체어 (5-E-11) — 카드에 들어갈 글에만, 원본 메시지는 그대로 ----
export interface CardMask {
	/** 쉼표·줄바꿈으로 나눈 말. 같은 길이의 ●로 가린다 */
	hide: string;
	/** "원래=바꿀말" 한 줄에 하나 (쉼표로 이어도 됨) */
	replace: string;
}

const split = (s: string) =>
	s
		.split(/[\n,]/)
		.map((x) => x.trim())
		.filter(Boolean);

/** 긴 말부터 바꾼다 (짧은 말이 긴 말의 일부를 먼저 먹지 않게). 대소문자는 구분하지 않는다 */
export function maskText(text: string, mask: CardMask): string {
	const esc = (s: string) => s.replace(/[.*+?^${}()|[\]\\]/g, "\\$&");
	const pairs: [string, string][] = split(mask.replace)
		.map((l) => l.split("="))
		.filter((p) => p.length >= 2 && p[0].trim())
		.map((p) => [p[0].trim(), p.slice(1).join("=").trim()]);
	let out = text;
	for (const [from, to] of pairs.sort((a, b) => b[0].length - a[0].length)) out = out.replace(new RegExp(esc(from), "gi"), to);
	for (const w of split(mask.hide).sort((a, b) => b.length - a.length)) out = out.replace(new RegExp(esc(w), "gi"), (m) => "●".repeat([...m].length));
	return out;
}
