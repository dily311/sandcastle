import { markdown, type Mark } from "$/ui/markdown";

export const ratios = { "1:1": 1, "3:4": 4 / 3, "5:4": 4 / 5, "9:16": 16 / 9 } as const;
export type Ratio = keyof typeof ratios;
export const designs = ["none", "quote", "bubble", "letter", "subtitle", "minimal"] as const;
export type Design = (typeof designs)[number];
export const aligns = ["left", "center", "right"] as const;
export type Align = (typeof aligns)[number];
export const fonts = ["story", "serif", "mono"] as const;
export type CardFont = (typeof fonts)[number];

export interface Colors {
	ground: string;
	text: string;
	muted: string;
	accent: string;
}
export interface Card {
	text: string;
	title: string;
	/** Small words under the text. */
	caption: string;
	ratio: Ratio;
	design: Design;
	colors: Colors;
	font: CardFont;
	align: Align;
	/** Null fits the text. */
	size: number | null;
	line: number | null;
	/** Room under a paragraph, in heights of a letter. */
	gap: number | null;
	shadow: boolean;
	picture: ImageBitmap | HTMLImageElement | null;
	/** Darkens the picture under the text. */
	shade: boolean;
}

/** The colors of a theme, read from where a theme sets them. */
export function colorsOf(theme: string, mode: string): Colors {
	const probe = document.createElement("div");
	Object.assign(probe.dataset, { theme, mode });
	document.body.append(probe);
	const style = getComputedStyle(probe);
	const read = (name: string) => style.getPropertyValue(name).trim();
	const colors = { ground: read("--bg-main"), text: read("--text-primary"), muted: read("--text-secondary"), accent: read("--yellow") };
	probe.remove();
	return colors;
}
/** Words to leave out, and words to say instead: `이름=그 사람, …`. For the card only. */
export function mask(text: string, hidden: string, replaced: string): string {
	const list = (value: string) => value.split(/[,\n]/).map(x => x.trim()).filter(Boolean);
	let out = text;
	for (const pair of list(replaced)) {
		const at = pair.indexOf("=");
		if (at > 0) out = out.replaceAll(pair.slice(0, at).trim(), pair.slice(at + 1).trim());
	}
	for (const word of list(hidden)) out = out.replaceAll(word, "○".repeat([...word].length));
	return out;
}

interface Style {
	bold?: boolean;
	italic?: boolean;
	mono?: boolean;
	struck?: boolean;
}
interface Run extends Style {
	text: string;
}
interface Line {
	runs: Run[];
	/** The last line of a paragraph has room under it. */
	ends: boolean;
}

/** The text as lines before any are broken to fit. */
export function linesOf(text: string): Line[] {
	const lines: Line[] = [];
	let line: Line = { runs: [], ends: false };
	const close = (ends: boolean) => {
		if (line.runs.length) lines.push({ ...line, ends });
		line = { runs: [], ends: false };
	};
	const say = (text: string, style: Style) => void (text && line.runs.push({ text, ...style }));
	const draw = (marks: Mark[], style: Style) => {
		for (const mark of marks) {
			if (mark.kind === "text" || mark.kind === "said") {
				mark.text.split("\n").forEach((part, i) => {
					if (i) close(false);
					say(part, style);
				});
			} else if (mark.kind === "break") close(false);
			else if (mark.kind === "rule") {
				close(true);
				say("───", style);
				close(true);
			} else if (mark.kind === "code" || mark.kind === "pre") {
				mark.text.split("\n").forEach((part, i) => {
					if (i) close(false);
					say(part, { ...style, mono: true });
				});
				if (mark.kind === "pre") close(true);
			} else if (mark.kind === "table") {
				for (const row of mark.rows) {
					row.forEach((cell, i) => {
						if (i) say("  |  ", style);
						draw([cell], style);
					});
					close(false);
				}
			} else if (mark.kind === "list") {
				mark.children.forEach((item, i) => {
					say(mark.ordered ? `${i + 1}. ` : "• ", style);
					draw([item], style);
					close(false);
				});
			} else {
				const block = mark.kind === "paragraph" || mark.kind === "heading" || mark.kind === "quote";
				if (block) close(true);
				draw(mark.children, { ...style, bold: style.bold || mark.kind === "strong" || mark.kind === "heading", italic: style.italic || mark.kind === "em" || mark.kind === "quote", struck: style.struck || mark.kind === "del" });
				if (block) close(true);
			}
		}
	};
	draw(markdown(text), {});
	close(false);
	return lines;
}

type Measure = (run: Run) => number;
/** Breaks a line at spaces, and inside a word only when it alone is too long. */
export function wrap(source: Line, width: number, measure: Measure): Line[] {
	const out: Line[] = [];
	let runs: Run[] = [];
	let used = 0;
	const next = () => {
		out.push({ runs, ends: false });
		runs = [];
		used = 0;
	};
	const put = (run: Run, size: number) => {
		const last = runs.at(-1);
		if (last && last.bold === run.bold && last.italic === run.italic && last.mono === run.mono && last.struck === run.struck) last.text += run.text;
		else runs.push({ ...run });
		used += size;
	};
	for (const { text, ...style } of source.runs) {
		for (const word of text.split(/(\s+)/).filter(Boolean)) {
			const run = { ...style, text: word };
			const size = measure(run);
			if (used + size <= width) {
				if (used || word.trim()) put(run, size);
				continue;
			}
			if (!word.trim()) {
				next();
				continue;
			}
			if (used) next();
			if (size <= width) {
				put(run, size);
				continue;
			}
			for (const letter of word) {
				const one = { ...style, text: letter };
				const wide = measure(one);
				if (used && used + wide > width) next();
				put(one, wide);
			}
		}
	}
	if (runs.length) out.push({ runs, ends: false });
	if (out.length) out[out.length - 1].ends = source.ends;
	return out;
}

const WIDTH = 1080;
const SMALLEST = 18;
const families: Record<CardFont, string> = { story: "--font-story", serif: "--font-serif", mono: "" };
const familyOf = (font: CardFont) => (font === "mono" ? "Consolas, ui-monospace, monospace" : getComputedStyle(document.documentElement).getPropertyValue(families[font]).trim());

export async function drawCard(card: Card): Promise<HTMLCanvasElement> {
	const family = familyOf(card.font);
	// A canvas does not wait for a font by itself.
	await Promise.all([500, 700].map(weight => document.fonts?.load(`${weight} 48px ${family}`, card.text.slice(0, 200)))).catch(() => {});
	const canvas = document.createElement("canvas");
	const height = Math.round(WIDTH * ratios[card.ratio]);
	canvas.width = WIDTH;
	canvas.height = height;
	const ctx = canvas.getContext("2d")!;
	const { design, colors, picture, align } = card;
	const text = card.text.trim().slice(0, 2000);

	const framed = design === "bubble" || design === "letter" || (picture !== null && (design === "quote" || design === "minimal"));
	const inset = framed ? 72 : 0;
	const pad = design === "none" || design === "minimal" ? 110 : 84;
	const tail = design === "bubble" ? 56 : 0;
	const width = WIDTH - 2 * (inset + pad);
	const source = linesOf(text);
	const setFont = (run: Style, size: number) => (ctx.font = `${run.italic ? "italic " : ""}${run.bold ? 700 : 500} ${size}px ${run.mono ? familyOf("mono") : family}`);

	const spacing = card.line ?? (design === "letter" ? 1.9 : 1.6);
	const gap = card.gap ?? 0.8;
	let size = card.size ?? (text.length > 600 ? 34 : text.length > 250 ? 40 : design === "minimal" ? 54 : 48);
	let lines: Line[];
	let body: number;
	for (;;) {
		const measure = (run: Run) => (setFont(run, size), ctx.measureText(run.text).width);
		lines = source.flatMap(line => wrap(line, width, measure));
		body = lines.reduce((sum, line, i) => sum + size * spacing + (line.ends && i < lines.length - 1 ? size * gap : 0), 0) + (card.title ? size * 1.4 : 0) + (card.caption ? size * 1.3 : 0);
		if (body + 2 * (pad + inset) + tail <= height || size <= SMALLEST) break;
		size -= 2;
	}

	if (picture) {
		const scale = Math.max(WIDTH / picture.width, height / picture.height);
		ctx.drawImage(picture, (WIDTH - picture.width * scale) / 2, (height - picture.height * scale) / 2, picture.width * scale, picture.height * scale);
	} else {
		ctx.fillStyle = colors.ground;
		ctx.fillRect(0, 0, WIDTH, height);
	}
	if (picture && card.shade) shadeOver(ctx, 0, height, 0.35, 0.35);

	let ink = colors.text;
	let quiet = colors.muted;
	const name = colors.accent;
	let top = (height - tail - body) / 2;
	if (design === "subtitle") {
		top = height - body - 72;
		shadeOver(ctx, top - 120, height, 0, 0.85);
	}
	if (design === "subtitle" || (picture && design === "none")) ink = quiet = "white";
	if (framed) {
		const box = { x: inset, y: top - pad, w: WIDTH - 2 * inset, h: body + 2 * pad };
		ctx.save();
		if (!picture) {
			// The sheet stands out from a ground of its own color.
			ctx.globalAlpha = 0.18;
			ctx.fillStyle = colors.accent;
			ctx.fillRect(0, 0, WIDTH, height);
		}
		ctx.globalAlpha = picture && design !== "letter" ? 0.92 : 1;
		ctx.fillStyle = colors.ground;
		ctx.beginPath();
		ctx.roundRect(box.x, box.y, box.w, box.h, design === "letter" ? 12 : 44);
		ctx.fill();
		if (design === "bubble") {
			ctx.beginPath();
			ctx.moveTo(box.x + 90, box.y + box.h - 2);
			ctx.lineTo(box.x + 76, box.y + box.h + tail);
			ctx.lineTo(box.x + 164, box.y + box.h - 2);
			ctx.fill();
		}
		ctx.restore();
	}
	if (design === "quote") {
		ctx.fillStyle = colors.accent;
		ctx.fillRect(inset + pad - 44, top, 10, body);
	}

	const left = inset + pad;
	const start = (wide: number) => (align === "left" ? left : align === "right" ? left + width - wide : left + (width - wide) / 2);
	ctx.textBaseline = "middle";
	if (design === "subtitle" || (picture && design === "none")) {
		ctx.shadowColor = "black";
		ctx.shadowBlur = 12;
	} else if (card.shadow) {
		ctx.shadowColor = "rgba(0, 0, 0, 0.35)";
		ctx.shadowBlur = 10;
		ctx.shadowOffsetY = 3;
	}
	const small = (words: string, scale: number, color: string, y: number) => {
		setFont({ bold: scale > 0.6 }, size * scale);
		ctx.fillStyle = color;
		ctx.fillText(words, start(ctx.measureText(words).width), y);
	};
	let y = top;
	if (card.title) {
		small(card.title, 0.7, name, y + size * 0.5);
		y += size * 1.4;
	}
	for (const [i, line] of lines.entries()) {
		const tall = size * spacing;
		const wide = line.runs.reduce((sum, run) => (setFont(run, size), sum + ctx.measureText(run.text).width), 0);
		let x = start(wide);
		for (const run of line.runs) {
			setFont(run, size);
			ctx.fillStyle = ink;
			const span = ctx.measureText(run.text).width;
			ctx.fillText(run.text, x, y + tall / 2);
			if (run.struck) ctx.fillRect(x, y + tall / 2, span, Math.max(2, size / 20));
			x += span;
		}
		if (design === "letter") {
			ctx.globalAlpha = 0.2;
			ctx.fillStyle = quiet;
			ctx.fillRect(left, y + tall * 0.92, width, 2);
			ctx.globalAlpha = 1;
		}
		y += tall + (line.ends && i < lines.length - 1 ? size * gap : 0);
	}
	if (card.caption) small(card.caption, 0.55, quiet, y + size * 0.75);
	return canvas;
}
/** Gets darker from top to bottom, from one strength to another. */
function shadeOver(ctx: CanvasRenderingContext2D, from: number, to: number, first: number, last: number) {
	ctx.save();
	const steps = 60;
	ctx.fillStyle = "black";
	for (let i = 0; i < steps; i++) {
		const y = Math.round(from + ((to - from) * i) / steps);
		ctx.globalAlpha = first + ((last - first) * i) / steps;
		ctx.fillRect(0, y, WIDTH, Math.round(from + ((to - from) * (i + 1)) / steps) - y);
	}
	ctx.restore();
}
export const pngOf = (canvas: HTMLCanvasElement) => new Promise<Blob>((done, fail) => canvas.toBlob(blob => (blob ? done(blob) : fail(new Error("no picture"))), "image/png"));
