import { addressOf, tagOf, type MediaTag } from "./external";
import { marked, type Token, type Tokens } from "marked";

/** What a story text may turn into. Nothing the model writes becomes markup of its own. */
export type Mark =
	| { kind: "text"; text: string }
	| { kind: "break" }
	| { kind: "rule" }
	| { kind: "code"; text: string }
	| { kind: "pre"; text: string }
	| { kind: "strong" | "em" | "del" | "paragraph" | "heading" | "quote" | "item" | "cell"; children: Mark[] }
	| { kind: "list"; ordered: boolean; children: Mark[] }
	| { kind: "table"; rows: Mark[][] }
	/** Something on another site. Only its address is known here. */
	| { kind: "media"; tag: MediaTag; url: string; alt: string };

const words = (text: string): Mark[] => (text ? [{ kind: "text", text }] : []);

/** `**"안녕"**하고` is not bold by the standard, because Korean puts letters right after the closing mark. */
function leftovers(text: string): Mark[] {
	const found = /\*\*(?=\S)([^*\n]+?)\*\*|\*(?=\S)([^*\n]+?)\*/.exec(text);
	if (!found) return words(text);
	const [all, strong, em] = found;
	return [
		...words(text.slice(0, found.index)),
		{ kind: strong ? "strong" : "em", children: words(strong ?? em) },
		...leftovers(text.slice(found.index + all.length)),
	];
}
const media = (href: string, alt: string): Mark[] | null => {
	const address = addressOf(href);
	return address && [{ kind: "media", tag: tagOf(address.url), url: address.url, alt }];
};
const attribute = (tag: string, name: string) => new RegExp(`\\s${name}\\s*=\\s*(?:"([^"]*)"|'([^']*)'|([^\\s>]+))`, "i").exec(tag)?.slice(1).find(Boolean)?.replace(/&amp;/g, "&") ?? "";
const inside = (tokens: Token[] | undefined) => (tokens ?? []).flatMap(convert);

function convert(token: Token): Mark[] {
	switch (token.type) {
		case "space":
		case "def":
			return [];
		case "paragraph":
			return [{ kind: "paragraph", children: inside(token.tokens) }];
		case "heading":
			// A line under a paragraph is a scene break, not a title.
			return token.raw.trimStart().startsWith("#")
				? [{ kind: "heading", children: inside(token.tokens) }]
				: [{ kind: "paragraph", children: inside(token.tokens) }, { kind: "rule" }];
		case "blockquote":
			return [{ kind: "quote", children: inside(token.tokens) }];
		case "list":
			return [{ kind: "list", ordered: token.ordered, children: (token as Tokens.List).items.map(item => ({ kind: "item", children: inside(item.tokens) })) }];
		case "table": {
			const { header, rows } = token as Tokens.Table;
			return [{ kind: "table", rows: [header, ...rows].map(row => row.map(cell => ({ kind: "cell", children: inside(cell.tokens) }))) }];
		}
		case "hr":
			return [{ kind: "rule" }];
		case "code":
			return token.codeBlockStyle === "indented" ? [{ kind: "paragraph", children: leftovers(token.text) }] : [{ kind: "pre", text: token.text }];
		case "codespan":
			return [{ kind: "code", text: token.text }];
		case "br":
			return [{ kind: "break" }];
		case "strong":
		case "em":
			return [{ kind: token.type, children: inside(token.tokens) }];
		case "del":
			// One tilde is a drawn-out voice: "안녕~ 뭐해~".
			return token.raw.startsWith("~~") ? [{ kind: "del", children: inside(token.tokens) }] : [...words("~"), ...inside(token.tokens), ...words("~")];
		case "link":
			return inside(token.tokens);
		case "text":
			return token.tokens ? inside(token.tokens) : leftovers(token.text);
		case "escape":
			return words(token.text);
		case "image":
			return media(token.href, token.text) ?? words(token.text);
		case "html":
			return (/^<img\b[^>]*>\s*$/i.test(token.raw) && media(attribute(token.raw, "src"), attribute(token.raw, "alt"))) || words(token.raw);
		default:
			return words(token.raw);
	}
}
export const markdown = (text: string): Mark[] => marked.lexer(text, { breaks: true, gfm: true }).flatMap(convert);
