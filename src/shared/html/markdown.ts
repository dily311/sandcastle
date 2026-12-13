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

export interface MarkdownOpts {
	allowHtml?: boolean;
}

export function renderMarkdown(text: string, opts: MarkdownOpts = {}): string {
	const raw = (opts.allowHtml ? withHtml : noHtml).parse(text) as string;
	return decorateSpeech(sanitizeHtml(raw));
}

export function renderUiHtml(html: string): string {
	const doc = document.implementation.createHTMLDocument("");
	doc.body.innerHTML = html;
	const texts: Text[] = [];
	const walker = doc.createTreeWalker(doc.body, NodeFilter.SHOW_TEXT);
	for (let n = walker.nextNode(); n; n = walker.nextNode()) {
		if (!n.parentElement?.closest("pre, code, style, script, textarea") && n.textContent?.trim()) {
			texts.push(n as Text);
		}
	}
	for (const t of texts) {
		const value = t.textContent ?? "";
		const multi = value.trim().includes("\n");
		const out = multi ? (noHtml.parse(value.trim()) as string) : (noHtml.parseInline(value) as string);
		const tpl = doc.createElement("template");
		tpl.innerHTML = out;
		t.replaceWith(tpl.content);
	}
	return decorateSpeech(sanitizeHtml(doc.body.innerHTML));
}

const SPEECH = /"[^"\n]+"|“[^”\n]+”/g;

function decorateSpeech(html: string): string {
	if (!html.includes('"') && !html.includes("“") && !html.includes("&quot;")) return html;
	const doc = new DOMParser().parseFromString(`<body>${html}</body>`, "text/html");
	const texts: Text[] = [];
	const walker = doc.createTreeWalker(doc.body, NodeFilter.SHOW_TEXT);
	for (let n = walker.nextNode(); n; n = walker.nextNode()) {
		if (!n.parentElement?.closest("pre, code, q") && SPEECH.test(n.textContent ?? "")) {
			texts.push(n as Text);
		}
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
	return doc.body.innerHTML;
}
