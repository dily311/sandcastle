// 각주 (M56): 마크다운 각주 `[^이름]`과 정의 줄 `[^이름]: 글`.
// - 정의 줄은 본문에서 빼고 메시지 끝에 번호 목록으로 모은다
// - 본문의 참조는 위첨자 번호로 (마우스를 올리면 각주 글)
// - 정의가 없는 참조·코드 블록 안은 그대로 둔다
// 마크다운으로 그리기 전에 참조를 표시 글자(사용 영역 문자)로 바꿔 두고, 그린 HTML에서 위첨자로 바꾼다.

const DEF = /^ {0,3}\[\^([^\]\s]+)\]:[ \t]*(.*)$/;
const REF = /\[\^([^\]\s]+)\](?!:)/g;
const MARK_OPEN = "\uE000";
const MARK_CLOSE = "\uE001";
const MARK = /\uE000(\d+)\uE001/g;

export interface Footnote {
	n: number;
	id: string;
	text: string;
}

/** 글에서 각주 정의를 떼고 참조를 표시 글자로. 각주가 없으면 글 그대로·빈 목록 */
export function extractFootnotes(content: string): { text: string; notes: Footnote[] } {
	if (!content.includes("[^")) return { text: content, notes: [] };
	const defs = new Map<string, string>();
	const kept: string[] = [];
	let fence = false;
	let last: string | null = null;
	for (const line of content.split("\n")) {
		if (/^\s*```/.test(line)) fence = !fence;
		const m = fence ? null : DEF.exec(line);
		if (m) {
			last = m[1];
			if (!defs.has(m[1])) defs.set(m[1], m[2].trim());
			continue;
		}
		// 정의 다음의 들여 쓴 줄은 그 각주에 이어 붙임
		if (!fence && last && /^( {2,}|\t)\S/.test(line)) {
			defs.set(last, `${defs.get(last)}\n${line.trim()}`.trim());
			continue;
		}
		last = null;
		kept.push(line);
	}
	if (!defs.size) return { text: content, notes: [] };
	const notes: Footnote[] = [];
	const numOf = new Map<string, number>();
	fence = false;
	const text = kept
		.map((line) => {
			if (/^\s*```/.test(line)) fence = !fence;
			if (fence) return line;
			// 줄 안 코드(`...`)는 건너뜀
			return line
				.split(/(`[^`]*`)/)
				.map((part, i) =>
					i % 2 === 1
						? part
						: part.replace(REF, (all, id: string) => {
								if (!defs.has(id)) return all;
								let n = numOf.get(id);
								if (n === undefined) {
									n = notes.length + 1;
									numOf.set(id, n);
									notes.push({ n, id, text: defs.get(id) ?? "" });
								}
								return `${MARK_OPEN}${n}${MARK_CLOSE}`;
							}),
				)
				.join("");
		})
		.join("\n")
		.replace(/\n+$/, "");
	// 참조가 없는 정의도 목록 끝에 (빼 버리면 글이 사라짐)
	for (const [id, t] of defs) if (!numOf.has(id)) notes.push({ n: notes.length + 1, id, text: t });
	return { text, notes };
}

const escAttr = (s: string) => s.replace(/&/g, "&amp;").replace(/"/g, "&quot;").replace(/</g, "&lt;").replace(/>/g, "&gt;");

/** 그린 HTML의 표시 글자를 위첨자 번호로 (각주 글은 title로) */
export function paintFootnoteRefs(html: string, notes: Footnote[]): string {
	if (!html.includes(MARK_OPEN)) return html;
	return html.replace(MARK, (_all, n: string) => {
		const note = notes[Number(n) - 1];
		return `<sup class="fn-ref" title="${escAttr(note?.text ?? "")}">${n}</sup>`;
	});
}

/** 표시 글자를 지운 글 (미리보기·검색용) */
export const stripFootnoteMarks = (s: string) => s.replace(MARK, "");
