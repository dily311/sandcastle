export type DiarySegment =
	| { kind: "text"; text: string }
	| { kind: "quote"; quote: string | null; seq: number; raw: string };

const QUOTE_WITH_SEQ_RE =
	/(?:(?:"([^"\n]+)"|“([^”\n]+)”|「([^」\n]+)」)\s*)?\[(?:event\s+)?seq:\s*(\d+)\]|\[#(\d+)\]/gi;

export function parseDiaryQuotes(text: string): DiarySegment[] {
	if (!text) return [];
	const segments: DiarySegment[] = [];
	let cursor = 0;

	for (const match of text.matchAll(QUOTE_WITH_SEQ_RE)) {
		const index = match.index ?? 0;
		if (index > cursor) {
			segments.push({ kind: "text", text: text.slice(cursor, index) });
		}
		const seqStr = match[4] ?? match[5];
		const seq = Number(seqStr);
		const quote = match[1] ?? match[2] ?? match[3] ?? null;
		if (Number.isInteger(seq) && seq > 0) {
			segments.push({
				kind: "quote",
				quote,
				seq,
				raw: match[0],
			});
		} else {
			segments.push({ kind: "text", text: match[0] });
		}
		cursor = index + match[0].length;
	}

	if (cursor < text.length) {
		segments.push({ kind: "text", text: text.slice(cursor) });
	}
	return segments;
}
