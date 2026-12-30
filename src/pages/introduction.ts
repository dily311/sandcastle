import { pageOf } from "$/pages/story/rendered";

const TAGS = /<(?:!doctype|html|body|script|style|canvas|svg|div|section|article|header|footer|main|nav|table|details|ul|ol|p|span|h[1-6]|img|video|audio|button|input|center|font|a)\b[^>]*>/i;

/** An introduction as a page, when it is one. Words without tags are Markdown and make none. */
export function introPage(text: string): { html: string | null; scripts: boolean } {
	if (!TAGS.test(text)) return { html: null, scripts: false };
	// One that begins with a tag was written as HTML all through. Among other words the tags stand in Markdown.
	const html = text.trimStart().startsWith("<") ? text : pageOf(text);
	return { html, scripts: /<script\b|\son[a-z]+\s*=/i.test(html) };
}
