export type CardBlock =
	| { kind: "text"; text: string }
	| { kind: "image"; src: string; alt?: string };

const BLOCK_SEL = "p, h1, h2, h3, h4, h5, h6, li, blockquote, pre, div";

function isNodeInRange(range: Range, node: Node): boolean {
	const nodeRange = document.createRange();
	nodeRange.selectNode(node);
	const startsBeforeEnd = range.compareBoundaryPoints(Range.START_TO_END, nodeRange) >= 0;
	const endsAfterStart = range.compareBoundaryPoints(Range.END_TO_START, nodeRange) <= 0;
	return startsBeforeEnd && endsAfterStart;
}

/** 선택한 DOM 범위에서 본문 텍스트와 이미지 에셋을 순서대로 추출한다 */
export function extractRangeBlocks(block: HTMLElement, range: Range, skip: (el: Element | null) => boolean): CardBlock[] {
	const blockOf = (el: Element | null): Element | null => {
		const b = el?.closest(BLOCK_SEL) ?? null;
		if (!b || b === block || b.classList.contains("md") || b.classList.contains("body") || b.classList.contains("content")) return null;
		return b;
	};
	const blocks: CardBlock[] = [];
	let text = "";
	let lastLine: Element | null = null;
	const flushText = () => {
		const t = text.trim();
		if (t) blocks.push({ kind: "text", text: t });
		text = "";
		lastLine = null;
	};
	const walker = document.createTreeWalker(block, NodeFilter.SHOW_TEXT | NodeFilter.SHOW_ELEMENT);
	for (let n = walker.nextNode(); n; n = walker.nextNode()) {
		if (!range.intersectsNode(n)) continue;
		if (n.nodeType === Node.ELEMENT_NODE) {
			const elem = n as Element;
			if (elem.tagName === "BR" && !skip(elem)) {
				if (isNodeInRange(range, elem) && text.length > 0) text += "\n";
			} else if (elem.tagName === "IMG" && !skip(elem) && !elem.closest(".avatar-btn, .sc-avatar")) {
				if (isNodeInRange(range, elem)) {
					const img = elem as HTMLImageElement;
					const src = img.currentSrc || img.getAttribute("src") || "";
					if (src) {
						flushText();
						blocks.push({ kind: "image", src, alt: img.alt || undefined });
					}
				}
			}
			continue;
		}
		if (skip(n.parentElement)) continue;
		const raw = n.textContent ?? "";
		const s = n === range.startContainer ? range.startOffset : 0;
		const e = n === range.endContainer ? range.endOffset : raw.length;
		const chunk = raw.slice(s, e);
		if (!chunk) continue;
		const line = blockOf(n.parentElement);
		if (lastLine && line && line !== lastLine && text.length > 0 && !text.endsWith("\n")) text += "\n";
		if (line) lastLine = line;
		text += chunk;
	}
	flushText();
	return blocks;
}

/** 선택한 DOM 범위에서 본문 텍스트를 추출한다 (<br> 및 블록 요소 경계의 줄바꿈을 보존) */
export function extractRangeText(block: HTMLElement, range: Range, skip: (el: Element | null) => boolean): string {
	return extractRangeBlocks(block, range, skip)
		.filter((b): b is { kind: "text"; text: string } => b.kind === "text")
		.map((b) => b.text)
		.join("\n");
}
