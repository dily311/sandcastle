// 프레임 없는 메신저·대화방 창은 빈 곳 어디든 잡아 끈다 (5-J-1, 카카오톡 PC처럼).
// 단추·입력칸·링크·말풍선 글처럼 누르거나 고를 수 있는 곳은 끌지 않는다.
const INTERACTIVE = "button, input, textarea, select, a, label, summary, [contenteditable=''], [contenteditable='true'], [role='button'], [role='slider'], [role='switch'], [role='tab'], [role='menuitem'], [draggable='true'], .no-drag";

/** 이 요소를 눌렀을 때 창을 끌까: 누를 수 있는 것 안이 아니고, 직접 가진 글자가 없을 때 (글은 고를 수 있게) */
export function shouldDrag(el: Element | null): boolean {
	if (!el) return false;
	if (el.closest(INTERACTIVE)) return false;
	for (const n of Array.from(el.childNodes)) if (n.nodeType === 3 && n.textContent?.trim()) return false;
	return !["IMG", "VIDEO", "CANVAS", "svg", "path"].includes(el.tagName);
}
