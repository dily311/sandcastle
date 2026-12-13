import { splitHtmlBlocks, splitSafeHtml, VOID_TAGS, wholeHtmlBlock } from "$shared/html/blocks";
import { renderMarkdown, SAY } from "$shared/html/markdown";
import { extractFootnotes, paintFootnoteRefs } from "$shared/html/footnotes";

export { SAY };

export type Block =
	| { kind: "md"; html: string }
	| { kind: "cg"; key: string }
	| { kind: "think"; html: string }
	| { kind: "illust"; path: string }
	| {
			kind: "html";
			code: string;
			scripts?: false;
			pin?: string;
	  };

const CG = /<cg>\s*([^<]+?)\s*<\/cg>/gi;
const ILLUST = /<illust>\s*([^<]+?)\s*<\/illust>/gi;

interface Opts {
	rawHtml?: boolean;
	safeHtml?: boolean;
	speakers?: boolean;
	avatarOf?: (name: string, emotion: string | null) => { src: string; full: string } | null;
}

export function hasRawHtml(content: string): boolean {
	return splitHtmlBlocks(content).some(
		(p) =>
			p.kind === "text" &&
			/<(div|p|br|span|img|video|audio|table|style|h\d|ul|ol|center|font|a|b|i|details)\b[^>]*>/i.test(
				p.text.replace(CG, ""),
			),
	);
}

const PIN_END_MARKER = "<!--/sc-pin-->";
const PIN_OPEN_RE =
	/<([a-z][\w-]*)\b(?:[^>"']|"[^"]*"|'[^']*')*?\bdata-sc-pin\s*=\s*(?:"(status(?::[^"]*)?)"|'(status(?::[^']*)?)'|(status(?::[^"'\s>]*)?))(?:[^>"']|"[^"]*"|'[^']*')*?>/gi;
const ANY_FENCE_RE = /```[ \t]*([\w-]*)[ \t]*\r?\n([\s\S]*?)\r?\n?```/g;

function findPinEnd(text: string, openEnd: number, tag: string): { innerEnd: number; fullEnd: number; afterEnd: number } {
	const markerIdx = text.indexOf(PIN_END_MARKER, openEnd);
	if (markerIdx !== -1 && !/\bdata-sc-pin\s*=\s*["']?status\b/i.test(text.slice(openEnd, markerIdx))) {
		const sub = text.slice(openEnd, markerIdx);
		const closeRe = new RegExp(`<\\/${tag}\\s*>\\s*$`, "i");
		const cm = closeRe.exec(sub);
		if (cm) {
			return {
				innerEnd: openEnd + cm.index,
				fullEnd: openEnd + cm.index + cm[0].trimEnd().length,
				afterEnd: markerIdx + PIN_END_MARKER.length,
			};
		}
	}
	const scan = /<!--[\s\S]*?-->|```[\s\S]*?```|<(\/?)([a-z][\w-]*)\b((?:[^>"']|"[^"]*"|'[^']*')*?)(\/?)>/gi;
	scan.lastIndex = openEnd;
	let depth = 1;
	for (let t = scan.exec(text); t; t = scan.exec(text)) {
		if (t[0].startsWith("<!--") || t[0].startsWith("```")) continue;
		const isClose = t[1] === "/";
		const tName = t[2].toLowerCase();
		const attrs = t[3];
		const selfClose = t[4] === "/";
		if (!isClose && /\bdata-sc-pin\s*=\s*["']?status\b/i.test(attrs)) {
			return { innerEnd: t.index, fullEnd: t.index, afterEnd: t.index };
		}
		if (tName !== tag || VOID_TAGS.has(tName) || selfClose) continue;
		depth += isClose ? -1 : 1;
		if (!depth) {
			const fullEnd = t.index + t[0].length;
			const afterEnd = text.slice(fullEnd).startsWith(PIN_END_MARKER) ? fullEnd + PIN_END_MARKER.length : fullEnd;
			return { innerEnd: t.index, fullEnd, afterEnd };
		}
	}
	return { innerEnd: text.length, fullEnd: text.length, afterEnd: text.length };
}

export function isolatePins(text: string): string {
	return splitPins(text)
		.map((p) => (p.pin ? `\n\n${p.text}\n\n` : p.text))
		.join("")
		.replace(/[ \t]+\n\n/g, "\n\n")
		.replace(/\n\n[ \t]+/g, "\n\n")
		.replace(/\n{3,}/g, "\n\n");
}

function splitPins(text: string): { pin: boolean; text: string; inner?: string; key?: string }[] {
	if (!/data-sc-pin/i.test(text)) return [{ pin: false, text }];
	const open = new RegExp(PIN_OPEN_RE.source, "gi");
	const out: { pin: boolean; text: string; inner?: string; key?: string }[] = [];
	let at = 0;
	for (let m = open.exec(text); m; m = open.exec(text)) {
		if (m.index < at) continue;
		const tag = m[1].toLowerCase();
		const key = m[2] ?? m[3] ?? m[4] ?? "status";
		const openEnd = m.index + m[0].length;
		const { innerEnd, fullEnd, afterEnd } = findPinEnd(text, openEnd, tag);
		if (m.index > at) out.push({ pin: false, text: text.slice(at, m.index) });
		out.push({ pin: true, text: text.slice(m.index, fullEnd), inner: text.slice(openEnd, innerEnd), key });
		at = afterEnd;
		open.lastIndex = afterEnd;
	}
	if (at < text.length) out.push({ pin: false, text: text.slice(at) });
	return out;
}

function pinToBlocks(full: string, inner: string, key: string): Block[] {
	if (!inner.trim()) return [];
	const fenced = wholeHtmlBlock(inner);
	if (fenced !== null) return [{ kind: "html", code: fenced, pin: key }];
	const parts = splitHtmlBlocks(inner);
	if (parts.some((p) => p.kind === "html")) {
		return parts.flatMap((p): Block[] =>
			p.kind === "html"
				? [{ kind: "html", code: p.code, pin: key }]
				: p.text.trim()
					? [{ kind: "html", code: p.text, scripts: false, pin: key }]
					: [],
		);
	}
	return [{ kind: "html", code: full, scripts: false }];
}

function plainToBlocks(text: string, opts: Opts): Block[] {
	if (!text.trim()) return [];
	return opts.safeHtml ? safeHtmlBlocks(text, opts) : textBlocks(text, opts);
}

export function toBlocks(content: string, opts: Opts = {}): Block[] {
	if (opts.rawHtml && hasRawHtml(content)) return blocksOf(content, opts);
	if (THINK.test(content)) {
		return content.split(THINK).flatMap((part, i): Block[] =>
			i % 2 === 1
				? part.trim()
					? [{ kind: "think", html: renderMarkdown(part.trim()) }]
					: []
				: part.trim()
					? noteBlocks(part, opts)
					: [],
		);
	}
	return noteBlocks(content, opts);
}

const THINK = /<think>([\s\S]*?)<\/think>/i;

function noteBlocks(content: string, opts: Opts): Block[] {
	const { text, notes } = extractFootnotes(content);
	if (!notes.length) return blocksOf(content, opts);
	const out = blocksOf(text, opts).map((b): Block =>
		b.kind === "md"
			? { ...b, html: paintFootnoteRefs(b.html, notes) }
			: b.kind === "html"
				? { ...b, code: paintFootnoteRefs(b.code, notes) }
				: b,
	);
	const items = notes.map((n) => `<li title="[^${n.id}]">${renderMarkdown(n.text, { allowHtml: opts.safeHtml })}</li>`).join("");
	out.push({ kind: "md", html: `<ol class="footnotes">${items}</ol>` });
	return out;
}

function blocksOf(content: string, opts: Opts): Block[] {
	if (opts.rawHtml && hasRawHtml(content)) {
		return [
			{
				kind: "html",
				code: content
					.replace(/```html\s*\n?|```/gi, "")
					.replace(/\n/g, "<br>\n")
					.replace(/(<br>\n)+(?=<\/?(div|p|ul|ol|li|table|tr|h\d)\b)/gi, "\n"),
			},
		];
	}
	if (!content.includes("```") && !/data-sc-pin/i.test(content)) {
		return plainToBlocks(content, opts);
	}
	const out: Block[] = [];
	const fenceRe = new RegExp(ANY_FENCE_RE.source, "g");
	const pinRe = new RegExp(PIN_OPEN_RE.source, "gi");
	let plainFrom = 0;
	let scanPos = 0;
	while (scanPos < content.length) {
		fenceRe.lastIndex = scanPos;
		pinRe.lastIndex = scanPos;
		const fm = fenceRe.exec(content);
		const pm = pinRe.exec(content);
		if (!fm && !pm) break;
		if (fm && (!pm || fm.index <= pm.index)) {
			const html = wholeHtmlBlock(fm[0]);
			const fenceEnd = fm.index + fm[0].length;
			if (html !== null) {
				out.push(...plainToBlocks(content.slice(plainFrom, fm.index), opts));
				out.push({ kind: "html", code: html });
				plainFrom = fenceEnd;
			}
			scanPos = fenceEnd;
		} else if (pm) {
			out.push(...plainToBlocks(content.slice(plainFrom, pm.index), opts));
			const tag = pm[1].toLowerCase();
			const key = pm[2] ?? pm[3] ?? pm[4] ?? "status";
			const openEnd = pm.index + pm[0].length;
			const { innerEnd, fullEnd, afterEnd } = findPinEnd(content, openEnd, tag);
			out.push(...pinToBlocks(content.slice(pm.index, fullEnd), content.slice(openEnd, innerEnd), key));
			plainFrom = afterEnd;
			scanPos = afterEnd;
		}
	}
	if (plainFrom < content.length) {
		out.push(...plainToBlocks(content.slice(plainFrom), opts));
	}
	return out;
}

function safeHtmlBlocks(text: string, opts: Opts): Block[] {
	return splitSafeHtml(text).flatMap<Block>((p) =>
		p.kind === "html" ? [{ kind: "html", code: p.code, scripts: false }] : textBlocks(p.text, opts),
	);
}

function textBlocks(content: string, opts: Opts): Block[] {
	const blocks: Block[] = [];
	content.split(ILLUST).forEach((part, k) => {
		if (k % 2 === 1) return void blocks.push({ kind: "illust", path: part.trim() });
		blocks.push(...cgBlocks(part, opts));
	});
	return blocks;
}

function cgBlocks(content: string, opts: Opts): Block[] {
	const blocks: Block[] = [];
	content.split(CG).forEach((chunk, i) => {
		if (i % 2 === 1) return void blocks.push({ kind: "cg", key: chunk.trim() });
		if (!chunk.trim()) return;
		const html = renderMarkdown(chunk, { allowHtml: opts.safeHtml, speakers: opts.speakers, avatarOf: opts.avatarOf });
		if (html.trim()) blocks.push({ kind: "md", html });
	});
	return blocks;
}

export function preview(content: string, max = 40): string {
	const t = content.replace(CG, "").replace(ILLUST, "").replace(/[*"“”`#>]/g, "").replace(/\s+/g, " ").trim();
	return t.length > max ? `${t.slice(0, max)}…` : t;
}

export function fillNames(text: string, names: { char?: string; user?: string }): string {
	return text.replace(/\{\{\s*(char|user)\s*\}\}/gi, (m, k: string) =>
		(k.toLowerCase() === "char" ? names.char : names.user) || m,
	);
}
