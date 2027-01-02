/** Measures where things on a page really begin and end, to find what stands a little beside the line of the others. */
export interface Finding {
	where: string;
	what: string;
	by: number;
	detail: string;
}
interface Ink {
	left: number;
	right: number;
	top: number;
	bottom: number;
	from: Element;
	/** Words end where they end. */
	words?: boolean;
}
const clear = (color: string) => /^(transparent|rgba\(.*, 0\)|#ffffff00)$/.test(color.trim()) || /\/ 0\)$/.test(color);

/** What can be seen of one element itself: its ground, line, picture, icon, or words. */
function inksOf(element: Element, ground: string): Ink[] {
	const style = getComputedStyle(element);
	if (style.visibility === "hidden" || style.display === "none" || Number(style.opacity) === 0) return [];
	const box = element.getBoundingClientRect();
	const found: Ink[] = [];
	const put = (r: { left: number; right: number; top: number; bottom: number }, words = false) => r.right - r.left > 1 && r.bottom - r.top > 1 && found.push({ left: r.left, right: r.right, top: r.top, bottom: r.bottom, from: element, words });
	if (element.classList.contains("sr-only")) return [];
	if (element.classList.contains("icon")) {
		const glyph = Number.parseFloat(getComputedStyle(element, "::before").width) || box.width;
		const by = (box.width - glyph) / 2;
		put({ left: box.left + by, right: box.right - by, top: box.top + by, bottom: box.bottom - by });
	} else if (/^(IMG|SVG|INPUT|TEXTAREA|SELECT|CANVAS|IFRAME|PROGRESS)$/i.test(element.tagName)) {
		if (box.width > 4) put(box);
	} else if ((!clear(style.backgroundColor) && style.backgroundColor !== ground) || (style.boxShadow !== "none" && !/rgba\([^)]*, 0\)/.test(style.boxShadow)) || Number.parseFloat(style.borderTopWidth) + Number.parseFloat(style.borderLeftWidth) > 0) put(box);
	for (const node of element.childNodes) {
		if (node.nodeType !== Node.TEXT_NODE || !node.textContent?.trim()) continue;
		const range = document.createRange();
		range.selectNodeContents(node);
		for (const r of range.getClientRects()) put({ left: Math.max(r.left, box.left), right: Math.min(r.right, box.right), top: r.top, bottom: r.bottom }, true);
	}
	return found;
}
function inks(root: Element): Ink[] {
	const found: Ink[] = [];
	const ground = getComputedStyle(root.closest("[data-region]") ?? root).backgroundColor;
	const walk = (element: Element) => {
		if (element.matches("dialog, [popover], [aria-hidden=true]:not(.icon), [data-art], [data-free]")) return;
		found.push(...inksOf(element, ground));
		if (!/^SVG$/i.test(element.tagName)) for (const child of element.children) walk(child);
	};
	walk(root);
	return found;
}
const name = (element: Element) => {
	const path: string[] = [];
	for (let one: Element | null = element; one && path.length < 3; one = one.parentElement) path.unshift(`${one.tagName.toLowerCase()}${[...one.classList].filter(c => !c.startsWith("svelte-")).map(c => `.${c}`).join("")}`);
	return `${path.join(" > ")} "${(element.getAttribute("aria-label") ?? element.textContent ?? "").trim().slice(0, 24)}"`;
};
/** Lines of things that stand beside each other. */
function rows(all: Ink[]): Ink[][] {
	const lines: Ink[][] = [];
	for (const ink of all.toSorted((a, b) => a.top - b.top)) {
		const line = lines.find(l => l.some(o => Math.min(o.bottom, ink.bottom) - Math.max(o.top, ink.top) > Math.min(o.bottom - o.top, ink.bottom - ink.top) * 0.5));
		if (line) line.push(ink);
		else lines.push([ink]);
	}
	return lines;
}
/** More than this is another place on purpose. Less than `SAME` is rounding. */
const NEAR = 14;
const SAME = 1.6;

/** `column` is what the page stands in. Everything that starts or ends near its edges has to be on them. */
export function audit(where: string, column: Element, skip = ""): Finding[] {
	const style = getComputedStyle(column);
	const box = column.getBoundingClientRect();
	const [left, right] = [box.left + Number.parseFloat(style.paddingLeft), box.right - Number.parseFloat(style.paddingRight)];
	const all = inks(column).filter(i => i.from !== column && !(skip && i.from.closest(skip)));
	const found: Finding[] = [];
	for (const row of rows(all)) {
		const first = row.reduce((a, b) => (b.left < a.left ? b : a));
		const last = row.reduce((a, b) => (b.right > a.right ? b : a));
		const [l, r] = [first.left - left, last.right - right];
		if (Math.abs(l) > SAME && Math.abs(l) < NEAR) found.push({ where, what: "left", by: Math.round(l * 10) / 10, detail: name(first.from) });
		if (Math.abs(r) > SAME && Math.abs(r) < NEAR && !(last.words && r < 0)) found.push({ where, what: "right", by: Math.round(r * 10) / 10, detail: name(last.from) });
	}
	const scroller = column.closest("[data-scroll], [role=tabpanel]");
	if (scroller) {
		const end = scroller.getBoundingClientRect().left + scroller.clientWidth;
		const out = all.reduce((a, b) => (b.right > a.right ? b : a), all[0]);
		if (out && out.right > end + 1) found.push({ where, what: "overflow", by: Math.round(out.right - end), detail: name(out.from) });
		else if (getComputedStyle(scroller).overflowX !== "hidden" && scroller.scrollWidth > scroller.clientWidth + 1) found.push({ where, what: "overflow", by: scroller.scrollWidth - scroller.clientWidth, detail: name(column) });
	}
	// Controls of one line stand on one middle.
	for (const element of column.querySelectorAll("*")) {
		if (skip && element.closest(skip)) continue;
		const own = getComputedStyle(element);
		if (own.display !== "flex" || !own.flexDirection.startsWith("row") || own.alignItems !== "center" || own.flexWrap !== "nowrap") continue;
		const controls = [...element.children].filter(c => c.matches("button, select, input, label, a") && c.getBoundingClientRect().height > 1).map(c => c.getBoundingClientRect());
		const middles = controls.map(r => (r.top + r.bottom) / 2);
		if (middles.length > 1 && Math.max(...middles) - Math.min(...middles) > SAME) found.push({ where, what: "middle", by: Math.round((Math.max(...middles) - Math.min(...middles)) * 10) / 10, detail: name(element) });
	}
	const seen = new Set<string>();
	return found.filter(f => !seen.has(`${f.what}${f.by}${f.detail.split(' "')[0]}`) && seen.add(`${f.what}${f.by}${f.detail.split(' "')[0]}`));
}
/** How far the first thing stands from the top. A page with a title is measured by the title. */
export function startOf(page: Element): number {
	const column = page.querySelector("header h2, .title h2, .bar h2") ?? page;
	const top = column.closest("[data-scroll], [role=tabpanel]")?.getBoundingClientRect().top ?? 0;
	return Math.round(Math.min(...inks(column).filter(i => i.words || i.from !== column).map(i => i.top)) - top);
}
/** The empty room between one line of things and the next, from the top down. */
export function gapsOf(column: Element, most = 6): number[] {
	const lines = rows(inks(column).filter(i => i.from !== column)).map(l => [Math.min(...l.map(i => i.top)), Math.max(...l.map(i => i.bottom))]);
	const gaps: number[] = [];
	let end = lines[0]?.[1] ?? 0;
	for (const [top, bottom] of lines.slice(1)) {
		if (top > end) gaps.push(Math.round(top - end));
		end = Math.max(end, bottom);
		if (gaps.length === most) break;
	}
	return gaps;
}
