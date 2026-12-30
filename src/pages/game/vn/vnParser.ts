import type { CardNodeV1 as Node } from "$/lib/bindings";
import { isPage, partsOf } from "$/pages/story/rendered";
import { markdown, type Mark } from "$/ui/markdown";

export interface Voice {
	personId: string | null;
	name: string;
	mood: string;
}
/** One stretch of an entry that is shown together: words of one voice, or something that is not cut up. */
export type Unit = { kind: "words"; voice: Voice | null; text: string } | { kind: "card"; voice: Voice | null; text: string; nodes: Node[] };

const segmenter = new Intl.Segmenter(undefined, { granularity: "grapheme" });
/** Letters as a person counts them. */
export const letters = (text: string): string[] => Array.from(segmenter.segment(text), part => part.segment);
export const lengthOf = (text: string) => letters(text).length;

const wordsOf = (marks: Mark[]): string =>
	marks
		.map(mark => {
			if (mark.kind === "break") return "\n";
			if (mark.kind === "rule") return "";
			if (mark.kind === "table") return mark.rows.map(row => wordsOf(row)).join("\n");
			if (mark.kind === "media") return mark.alt;
			return "children" in mark ? wordsOf(mark.children) : mark.text;
		})
		.join("");

/** Words that stay words when their marks are taken off. */
const flowing = (mark: Mark): boolean => mark.kind === "text" || mark.kind === "break" || mark.kind === "code" || ((mark.kind === "strong" || mark.kind === "em" || mark.kind === "del" || mark.kind === "paragraph" || mark.kind === "heading") && mark.children.every(flowing));

export const textOf = (nodes: Node[]): string => nodes.map(n => (n.kind === "markdown" ? wordsOf(markdown(n.text)) : n.text) + textOf(n.children)).join("");

const inWords = (nodes: Node[]): boolean => nodes.every(n => n.kind === "markdown" || (n.kind === "text" && inWords(n.children)));

function paragraphs(node: Node, voice: Voice | null): Unit[] {
	const card = (): Unit[] => [{ kind: "card", voice, text: textOf([node]), nodes: [node] }];
	if (isPage(node.text) || partsOf(node.text).some(part => part.words === undefined)) return card();
	const marks = markdown(node.text);
	if (!marks.every(mark => mark.kind === "rule" || flowing(mark))) return card();
	return marks.flatMap(mark => {
		const text = wordsOf([mark]).trim();
		return text ? [{ kind: "words" as const, voice, text }] : [];
	});
}

/** Reads an entry as the stage shows it. Only `speech` says who talks; quotation marks do not. Everyone else's words are the `teller`'s. Choices are offered at the end and are not lines. */
export function unitsOf(nodes: Node[], teller: Voice | null): Unit[] {
	return nodes.flatMap(node => {
		if (node.kind === "choice") return [];
		if (node.kind === "markdown") return paragraphs(node, teller);
		if (node.kind === "speech") {
			const voice = { personId: node.props.personId || null, name: node.props.name ?? "", mood: node.props.mood ?? "" };
			if (inWords(node.children)) return node.children.flatMap(child => (child.kind === "markdown" ? paragraphs(child, voice) : [{ kind: "words" as const, voice, text: textOf([child]) }]));
			return unitsOf(node.children, voice);
		}
		if (node.kind === "text" && !node.children.length) return node.text.trim() ? [{ kind: "words", voice: teller, text: node.text.trim() }] : [];
		if (node.kind === "divider") return [];
		return [{ kind: "card", voice: teller, text: textOf([node]), nodes: [node] }];
	});
}
