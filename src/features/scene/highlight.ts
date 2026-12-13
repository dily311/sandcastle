export const NOT_BODY = ".who, .actions, .swipe, .tr-note, .fold, .folded-line, figcaption, button, textarea, input";
const SKIP = NOT_BODY;

interface Flat {
	text: string;
	at: { node: Text; offset: number }[];
}

function flatten(root: Element): Flat {
	const walker = document.createTreeWalker(root, NodeFilter.SHOW_TEXT);
	const text: string[] = [];
	const at: Flat["at"] = [];
	for (let n = walker.nextNode() as Text | null; n; n = walker.nextNode() as Text | null) {
		const parent = n.parentElement;
		if (!parent || parent.closest(SKIP)) continue;
		const data = n.data;
		for (let i = 0; i < data.length; i++) {
			if (/\s/.test(data[i])) continue;
			text.push(data[i]);
			at.push({ node: n, offset: i });
		}
	}
	return { text: text.join(""), at };
}

const squash = (s: string) => s.replace(/\s+/g, "");

export function findTextRange(root: Element, text: string): Range | null {
	const needle = squash(text);
	if (!needle) return null;
	const flat = flatten(root);
	const i = flat.text.indexOf(needle);
	if (i < 0) return null;
	const a = flat.at[i];
	const b = flat.at[i + needle.length - 1];
	const range = document.createRange();
	range.setStart(a.node, a.offset);
	range.setEnd(b.node, b.offset + 1);
	return range;
}

export const MARK_COLORS = ["accent", "yellow", "green", "blue", "pink", "purple"] as const;
export type MarkColor = (typeof MARK_COLORS)[number];
const nameOf = (c: MarkColor | undefined) => (!c || c === "accent" ? "bookmark" : `bookmark-${c}`);

const byOwner = new Map<string, { range: Range; color?: MarkColor }[]>();
const supported = () => typeof CSS !== "undefined" && "highlights" in CSS && typeof Highlight !== "undefined";

function apply() {
	if (!supported()) return;
	const groups = new Map<string, Range[]>(MARK_COLORS.map((c) => [nameOf(c), []]));
	for (const list of byOwner.values()) for (const p of list) groups.get(nameOf(p.color))?.push(p.range);
	for (const [name, ranges] of groups) {
		if (ranges.length) CSS.highlights.set(name, new Highlight(...ranges));
		else CSS.highlights.delete(name);
	}
}

export function paintBookmarks(owner: string, ranges: { range: Range; color?: MarkColor }[]) {
	if (ranges.length) byOwner.set(owner, ranges);
	else byOwner.delete(owner);
	apply();
}
