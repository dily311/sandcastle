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

const painted = new Map<string, Map<string, Range[]>>();
/** Colors passages without touching the page, by the name of a highlight in `base.css`. `owner` replaces what it painted before. */
export function paint(owner: string, ranges: Record<string, Range[]>) {
	if (typeof CSS === "undefined" || !("highlights" in CSS)) return;
	const before = painted.get(owner);
	const now = new Map(Object.entries(ranges));
	if (now.size) painted.set(owner, now);
	else painted.delete(owner);
	for (const name of new Set([...(before?.keys() ?? []), ...now.keys()])) {
		const all = [...painted.values()].flatMap(own => own.get(name) ?? []);
		if (all.length) CSS.highlights.set(name, new Highlight(...all));
		else CSS.highlights.delete(name);
	}
}

export interface Passage {
	seq: string;
	text: string;
	/** How many times the same words come before it in the entry. */
	nth: number;
	range: Range;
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
	if (!text) return null;
	const before = document.createRange();
	before.setStart(entry.querySelector(".body") ?? root, 0);
	before.setEnd(range.startContainer, range.startOffset);
	return { seq: entry.dataset.seq!, text, nth: count(bare(before.toString()), bare(text)), range, box };
}
const MARKS = /[\s*_`~#>]/;
const bare = (text: string) => text.replace(/[\s*_`~#>]/g, "");
const count = (text: string, words: string) => (words ? text.split(words).length - 1 : 0);
/** `body` with other words in one place. The page shows it without its Markdown marks, so those are passed over. Null when the words are not there. */
export function replaced(body: string, words: string, nth: number, next: string): string | null {
	const wanted = bare(words);
	const at = [...body.matchAll(/[^]/g)].flatMap(({ 0: c, index }) => (MARKS.test(c) ? [] : [index]));
	const flat = at.map(i => body[i]).join("");
	let from = -1;
	for (let i = 0; i <= nth; i++) {
		const found = flat.indexOf(wanted, from + 1);
		if (found < 0) break;
		from = found;
	}
	if (!wanted || from < 0) return null;
	let [before, inside, after] = [body.slice(0, at[from]), body.slice(at[from], at[from + wanted.length - 1] + 1), body.slice(at[from + wanted.length - 1] + 1)];
	// A mark whose pair is outside goes with it when nothing stands between, and stays otherwise.
	for (const mark of new Set(inside.match(/([*_~`])\1*/g))) {
		const pairs = (text: string) => text.split(mark).length - 1;
		if (pairs(inside) % 2 === 0) continue;
		if (pairs(before) % 2) [before, next] = before.endsWith(mark) ? [before.slice(0, -mark.length), next] : [before.replace(/\s*$/, space => mark + space), next];
		else if (after.startsWith(mark)) after = after.slice(mark.length);
		else after = after.replace(/^\s*/, space => space + mark);
	}
	return before + next + after;
}
/** The text of a range, with a line break between its paragraphs. */
function blocks(range: Range): string {
	const holder = document.createElement("div");
	holder.append(range.cloneContents());
	for (const br of holder.querySelectorAll("br")) br.replaceWith("\n");
	for (const block of holder.querySelectorAll("p, li, h4, blockquote, pre, tr")) block.append("\n");
	return (holder.textContent ?? "").replace(/[ \t]*\n[ \t]*/g, "\n").replace(/\n{3,}/g, "\n\n");
}
