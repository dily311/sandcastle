import { mediaPlaceholder } from "./media";

const ALLOWED = new Set([
	"details",
	"summary",
	"div",
	"span",
	"p",
	"br",
	"hr",
	"b",
	"i",
	"u",
	"s",
	"del",
	"ins",
	"kbd",
	"strong",
	"em",
	"small",
	"big",
	"mark",
	"sup",
	"sub",
	"h1",
	"h2",
	"h3",
	"h4",
	"h5",
	"h6",
	"blockquote",
	"pre",
	"code",
	"center",
	"font",
	"ul",
	"ol",
	"li",
	"dl",
	"dt",
	"dd",
	"table",
	"thead",
	"tbody",
	"tfoot",
	"tr",
	"th",
	"td",
	"caption",
	"colgroup",
	"col",
	"img",
	"figure",
	"figcaption",
	"ruby",
	"rt",
	"rp",
	"abbr",
	"q",
	"cite",
]);

const DROP = new Set([
	"script",
	"style",
	"iframe",
	"frame",
	"frameset",
	"object",
	"embed",
	"link",
	"meta",
	"base",
	"form",
	"input",
	"button",
	"textarea",
	"select",
	"option",
	"svg",
	"math",
	"noscript",
	"template",
	"audio",
	"video",
	"source",
	"canvas",
	"dialog",
	"portal",
]);

const ATTRS = new Set([
	"class",
	"title",
	"style",
	"open",
	"colspan",
	"rowspan",
	"align",
	"valign",
	"width",
	"height",
	"color",
	"face",
	"size",
	"alt",
	"src",
	"start",
	"type",
	"lang",
	"dir",
]);

function cleanStyle(style: string): string {
	return style
		.split(";")
		.map((d) => d.trim())
		.filter(
			(d) =>
				d &&
				!/url\s*\(|expression|behavior|-moz-binding|javascript:/i.test(d) &&
				!/^position\s*:\s*(fixed|sticky)/i.test(d),
		)
		.join("; ");
}

export interface SanitizeOpts {
	extraTags?: readonly string[];
	extraAttrs?: readonly string[];
}

function cleanNode(node: Element | DocumentFragment, doc: Document, allowed: Set<string>, attrs: Set<string>) {
	for (const child of [...node.children]) {
		const tag = child.tagName.toLowerCase();
		if (tag === "img" || tag === "audio" || tag === "video") {
			const src = child.getAttribute("src") ?? child.querySelector("source[src]")?.getAttribute("src") ?? "";
			const marker = mediaPlaceholder(tag, src, child.getAttribute("alt") ?? child.getAttribute("title") ?? "");
			if (marker) {
				child.replaceWith(marker);
				continue;
			}
		}
		if (DROP.has(tag)) {
			child.remove();
			continue;
		}
		cleanNode(child, doc, allowed, attrs);
		if (tag === "a") {
			const span = doc.createElement("span");
			const href = child.getAttribute("href");
			if (href && /^https?:/i.test(href.trim())) span.setAttribute("title", href);
			span.className = "html-link";
			span.append(...child.childNodes);
			child.replaceWith(span);
			continue;
		}
		if (!allowed.has(tag)) {
			child.replaceWith(...child.childNodes);
			continue;
		}
		for (const attr of [...child.attributes]) {
			const name = attr.name.toLowerCase();
			if (!attrs.has(name)) child.removeAttribute(attr.name);
			else if (name === "style") child.setAttribute("style", cleanStyle(attr.value));
			else if (name === "src" && !(tag === "img" && /^data:image\//i.test(attr.value.trim()))) {
				child.removeAttribute(attr.name);
			}
		}
		if (tag === "img") child.setAttribute("loading", "lazy");
	}
}

export function sanitizeHtml(html: string, opts: SanitizeOpts = {}): string {
	const tpl = document.createElement("template");
	tpl.innerHTML = html;
	const allowed = opts.extraTags?.length
		? new Set([...ALLOWED, ...opts.extraTags.filter((t) => !DROP.has(t) && t !== "a")])
		: ALLOWED;
	const attrs = opts.extraAttrs?.length
		? new Set([...ATTRS, ...opts.extraAttrs.filter((a) => !/^on/i.test(a) && a !== "href")])
		: ATTRS;
	cleanNode(tpl.content, tpl.content.ownerDocument, allowed, attrs);
	return tpl.innerHTML;
}

export function htmlWithBreaks(html: string): string {
	const BLOCK =
		"div|p|ul|ol|li|table|thead|tbody|tr|td|th|h\\d|details|summary|blockquote|pre|hr|dl|dt|dd|figure|center";
	return html
		.trim()
		.replace(/\n/g, "<br>\n")
		.replace(new RegExp(`(<br>\\n)+(?=\\s*<\\/?(${BLOCK})\\b)`, "gi"), "\n")
		.replace(new RegExp(`(<\\/?(${BLOCK})\\b[^>]*>)\\s*<br>\\n`, "gi"), "$1\n");
}
