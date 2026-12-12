// 폰 캡처 (5-K-4): 지금 화면에 보이는 배경을 그림에도. 스크롤 영역은 투명이라 위로 올라가며
// 처음 만나는 배경(그림 또는 색)을 쓰고, 그 요소의 ::before 막(대화방 배경 위의 어둡게 한 층)도 겹친다.

export type Backdrop = { color: string; image: string; size: string; position: string; repeat: string };

/** 하나를 찍으면 시작점, 두 번째 탭은 양 끝을 포함한 범위, 다음 탭은 새 시작점이다. */
export function selectCaptureRange(ordered: readonly string[], picked: ReadonlySet<string>, id: string): Set<string> {
	const end = ordered.indexOf(id);
	if (end < 0) return new Set();
	const start = picked.size === 1 ? ordered.indexOf([...picked][0]) : -1;
	if (start < 0) return new Set([id]);
	if (start === end) return new Set();
	return new Set(ordered.slice(Math.min(start, end), Math.max(start, end) + 1));
}

const clear = (c: string) => !c || c === "transparent" || /rgba\([^)]*,\s*0\)$/.test(c);

export function captureBackdrop(start: HTMLElement): Backdrop {
	for (let el: HTMLElement | null = start; el; el = el.parentElement) {
		const cs = getComputedStyle(el);
		const hasImage = cs.backgroundImage && cs.backgroundImage !== "none";
		if (!hasImage && clear(cs.backgroundColor)) continue;
		const layers: string[] = [];
		const before = getComputedStyle(el, "::before");
		const alpha = Number(before.opacity);
		if (before.content !== "none" && !clear(before.backgroundColor) && alpha > 0) {
			const tint = `color-mix(in srgb, ${before.backgroundColor} ${Math.round(Math.min(1, alpha) * 100)}%, transparent)`;
			layers.push(`linear-gradient(${tint}, ${tint})`);
		}
		if (hasImage) layers.push(cs.backgroundImage);
		// 막은 늘 꽉 채우고, 배경 그림은 원래 크기·자리 규칙을 따른다
		const tints = layers.length - (hasImage ? 1 : 0);
		const each = (tint: string, own: string) => [...Array(tints).fill(tint), ...(hasImage ? [own] : [])].join(", ");
		return {
			color: clear(cs.backgroundColor) ? "" : cs.backgroundColor,
			image: layers.join(", "),
			size: each("100% 100%", cs.backgroundSize),
			position: each("0% 0%", cs.backgroundPosition),
			repeat: each("no-repeat", cs.backgroundRepeat),
		};
	}
	return { color: "", image: "", size: "", position: "", repeat: "" };
}
