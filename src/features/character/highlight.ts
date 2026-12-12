// 북마크한 글을 본문에서 찾아 형광펜처럼 칠한다.
// 본문을 고치지 않고 CSS Custom Highlight API(::highlight(bookmark))로 범위만 칠하므로 글·복사·선택에 영향이 없다.
// 칠하는 색은 shared/ui/base.css의 ::highlight(bookmark)·::highlight(bookmark-<색>) (북마크마다 고른 형광펜 색).

/**
 * 본문이 아닌 곳: 머리줄(번호·이름·시각)·도구 줄·번역 안내·접기·CG 그림 이름·버튼.
 * 북마크 글을 뽑을 때(SelectionMenu)와 칠할 때(여기)가 같은 것을 빼야 고른 글을 다시 찾을 수 있다.
 */
export const NOT_BODY = ".who, .actions, .swipe, .tr-note, .fold, .folded-line, figcaption, button, textarea, input";
const SKIP = NOT_BODY;

interface Flat {
	text: string;
	at: { node: Text; offset: number }[];
}

/**
 * 본문 글에서 공백을 모두 뺀 한 줄과, 각 글자가 어느 글 노드의 몇 번째인지.
 * 고른 글(selection.toString)은 문단·`<br>`·목록 사이에 줄바꿈이 들어가지만 본문의 글 노드에는 없으므로
 * 공백을 양쪽에서 다 빼고 맞춘다 (여러 줄 북마크가 말풍선에서 안 칠해지던 버그).
 */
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

/** 본문(root)에서 text가 있는 자리를 Range로. 못 찾으면 null (글이 고쳐졌거나 다른 스와이프) */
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

// ---- 칠하기: 메시지마다 범위를 두고 색마다 한 Highlight로 묶어 등록 ----
/** 형광펜 색. "accent"는 테마 강조색 (색을 고르지 않은 예전 북마크도 이것) */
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

/** owner(메시지 id)의 북마크 범위를 바꿔 칠한다. 빈 배열이면 지움 */
export function paintBookmarks(owner: string, ranges: { range: Range; color?: MarkColor }[]) {
	if (ranges.length) byOwner.set(owner, ranges);
	else byOwner.delete(owner);
	apply();
}
