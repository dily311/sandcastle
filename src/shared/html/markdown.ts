// GitHub Flavored Markdown → 표시용 HTML (5-E-27, ADR-004 추가).
import { Marked, type Tokens } from "marked";
import { sanitizeHtml } from "./sanitize";

const esc = (s: string) => s.replace(/&/g, "&amp;").replace(/</g, "&lt;").replace(/>/g, "&gt;");

function makeMarked(allowHtml: boolean) {
	const m = new Marked({ gfm: true, breaks: true, async: false });
	m.use({
		renderer: {
			html(token: Tokens.HTML | Tokens.Tag) {
				if (allowHtml) return token.text;
				return token.block ? `<p>${esc(token.text.trim()).replace(/\n/g, "<br>")}</p>\n` : esc(token.text);
			},
			checkbox({ checked }: Tokens.Checkbox) {
				return `<span class="task">${checked ? "☑" : "☐"}</span>`;
			},
		},
	});
	return m;
}
const withHtml = makeMarked(true);
const noHtml = makeMarked(false);

/** 다인봇 (5-F-2): 줄이 `이름: 대사`면 말한 사람 (이름은 24자 안, 지문·대사 기호로 시작하지 않음) */
export const SAY = /^([^:：*"“\s][^:：*"“\n]{0,23})(?::\s+|：\s*)/;

export interface MarkdownOpts {
	allowHtml?: boolean;
	speakers?: boolean;
	avatarOf?: (name: string, emotion: string | null) => { src: string; full: string } | null;
}

function splitSpeakerLines(text: string): string {
	let fence = false;
	return text
		.split("\n")
		.map((line, i, all) => {
			if (/^\s*```/.test(line)) fence = !fence;
			const prev = all[i - 1];
			return !fence && i > 0 && prev?.trim() && SAY.test(line.trim()) ? `\n${line}` : line;
		})
		.join("\n");
}

export function renderMarkdown(text: string, opts: MarkdownOpts = {}): string {
	const src = opts.speakers ? splitSpeakerLines(text) : text;
	const raw = (opts.allowHtml ? withHtml : noHtml).parse(src) as string;
	return decorate(sanitizeHtml(raw), opts);
}

export function renderUiHtml(html: string, opts: MarkdownOpts = {}): string {
	const doc = document.implementation.createHTMLDocument("");
	doc.body.innerHTML = html;
	const texts: Text[] = [];
	const walker = doc.createTreeWalker(doc.body, NodeFilter.SHOW_TEXT);
	for (let n = walker.nextNode(); n; n = walker.nextNode()) {
		if (!n.parentElement?.closest("pre, code, style, script, textarea") && n.textContent?.trim()) texts.push(n as Text);
	}
	for (const t of texts) {
		const value = t.textContent ?? "";
		const multi = value.trim().includes("\n");
		const out = multi ? (noHtml.parse(value.trim()) as string) : (noHtml.parseInline(value) as string);
		const tpl = doc.createElement("template");
		tpl.innerHTML = out;
		t.replaceWith(tpl.content);
	}
	return decorate(sanitizeHtml(doc.body.innerHTML), { ...opts, speakers: false });
}

const SPEECH = /"[^"\n]+"|“[^”\n]+”/g;

function decorate(html: string, opts: MarkdownOpts): string {
	if (!html.includes('"') && !html.includes("“") && !html.includes("&quot;") && !opts.speakers) return html;
	const doc = new DOMParser().parseFromString(`<body>${html}</body>`, "text/html");
	const texts: Text[] = [];
	const walker = doc.createTreeWalker(doc.body, NodeFilter.SHOW_TEXT);
	for (let n = walker.nextNode(); n; n = walker.nextNode()) {
		if (!n.parentElement?.closest("pre, code, q") && SPEECH.test(n.textContent ?? "")) texts.push(n as Text);
		SPEECH.lastIndex = 0;
	}
	for (const t of texts) {
		const value = t.textContent ?? "";
		const frag = doc.createDocumentFragment();
		let last = 0;
		for (const m of value.matchAll(SPEECH)) {
			if (m.index! > last) frag.append(value.slice(last, m.index));
			const q = doc.createElement("q");
			q.textContent = m[0];
			frag.append(q);
			last = m.index! + m[0].length;
		}
		if (last < value.length) frag.append(value.slice(last));
		t.replaceWith(frag);
	}
	if (opts.speakers) {
		for (const p of doc.body.querySelectorAll(":scope > p")) {
			const first = p.firstChild;
			if (!(first instanceof Text)) continue;
			const m = SAY.exec(first.textContent ?? "");
			if (!m) continue;
			const rest = (first.textContent ?? "").slice(m[0].length);
			if (!rest.trim() && !first.nextSibling) continue;
			const bar = m[1].indexOf("|");
			const name = (bar < 0 ? m[1] : m[1].slice(0, bar)).trim();
			const emotion = bar < 0 ? null : m[1].slice(bar + 1).trim() || null;
			first.textContent = rest;
			const who = doc.createElement("span");
			who.className = "who sc-speaker";
			if (emotion) who.dataset.emotion = emotion;
			const look = opts.avatarOf?.(name, emotion);
			const av = doc.createElement(look ? "img" : "span");
			av.className = "av";
			if (look) {
				av.setAttribute("src", look.src);
				av.setAttribute("alt", name);
				av.setAttribute("title", name);
				av.dataset.name = name;
				av.dataset.full = look.full;
			} else av.textContent = [...name][0] ?? "?";
			who.append(av);
			const line = doc.createElement("span");
			line.className = "line";
			if (!look) {
				const b = doc.createElement("b");
				b.className = "who name";
				b.textContent = name;
				line.append(b, " ");
			}
			line.append(...Array.from(p.childNodes));
			p.replaceChildren(who, line);
			p.classList.add("say");
			if (look) p.classList.add("pic");
		}
	}
	return doc.body.innerHTML;
}
