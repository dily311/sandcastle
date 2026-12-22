/** Words picked in an entry, and finding them there again. Spaces are left out of the comparison: a selection has line breaks where the page has separate paragraphs. */
interface Flat {
	text: string;
	at: { node: Text; offset: number }[];
}
function flatten(root: Element): Flat {
	const walker = document.createTreeWalker(root, NodeFilter.SHOW_TEXT);
	let text = "";
	const at: Flat["at"] = [];
	while (walker.nextNode()) {
		const node = walker.currentNode as Text;
		for (let i = 0; i < node.data.length; i++) {
			if (/\s/.test(node.data[i])) continue;
			text += node.data[i];
			at.push({ node, offset: i });
		}
	}
	return { text, at };
}
export function rangeOf(root: Element, words: string): Range | null {
	const wanted = words.replace(/\s+/g, "");
	const flat = flatten(root);
	const from = wanted ? flat.text.indexOf(wanted) : -1;
	if (from < 0) return null;
	const [first, last] = [flat.at[from], flat.at[from + wanted.length - 1]];
	const range = document.createRange();
	range.setStart(first.node, first.offset);
	range.setEnd(last.node, last.offset + 1);
	return range;
}

const NAME = "bookmark";
const painted = new Map<string, Range[]>();
/** Colors passages without touching the page. `owner` replaces what it painted before. */
export function paint(owner: string, ranges: Range[]) {
	if (typeof CSS === "undefined" || !("highlights" in CSS)) return;
	if (ranges.length) painted.set(owner, ranges);
	else painted.delete(owner);
	const all = [...painted.values()].flat();
	if (all.length) CSS.highlights.set(NAME, new Highlight(...all));
	else CSS.highlights.delete(NAME);
}

export interface Passage {
	seq: string;
	text: string;
	box: DOMRect;
}
/** What is selected, cut to the words of the entry where the selection began. */
export function selected(within: HTMLElement): Passage | null {
	const selection = window.getSelection();
	if (!selection || selection.isCollapsed || !selection.rangeCount) return null;
	const body = (node: Node | null) => (node instanceof Element ? node : node?.parentElement)?.closest<HTMLElement>("[data-seq] .text");
	const root = body(selection.anchorNode) ?? body(selection.focusNode);
	const entry = root?.closest<HTMLElement>("[data-seq]");
	if (!root || !entry || !within.contains(root)) return null;
	const range = selection.getRangeAt(0).cloneRange();
	if (!root.contains(range.startContainer)) range.setStart(root, 0);
	if (!root.contains(range.endContainer)) range.setEnd(root, root.childNodes.length);
	const box = range.getBoundingClientRect();
	const text = blocks(range).trim();
	return text ? { seq: entry.dataset.seq!, text, box } : null;
}
/** The text of a range, with a line break between its paragraphs. */
function blocks(range: Range): string {
	const holder = document.createElement("div");
	holder.append(range.cloneContents());
	for (const br of holder.querySelectorAll("br")) br.replaceWith("\n");
	for (const block of holder.querySelectorAll("p, li, h4, blockquote, pre, tr")) block.append("\n");
	return (holder.textContent ?? "").replace(/[ \t]*\n[ \t]*/g, "\n").replace(/\n{3,}/g, "\n\n");
}
