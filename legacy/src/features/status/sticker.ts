// 상태창 스티커 (사용자 요청): 따로 띄운 상태창을 끌어 옮기는 스티커(그림·이모지)로 — 누르면 펼치고 다시 누르면 접는다.
// 여기는 화면과 상관없는 계산만 (묶기·이름·자리 맞추기). 저장은 statusView.svelte.ts
import type { Block } from "$features/character/format";
import { isStatusPin, pinKey } from "./pin";

/** 스티커 모양: 이모지(글자) 또는 그림(앱 갤러리 파일 경로) */
export type StickerLook = { kind: "emoji"; text: string } | { kind: "image"; path: string };

/** 아무것도 고르지 않았을 때 */
export const DEFAULT_STICKER_EMOJI = "📋";
/** 캐릭터의 상태창 틀(변수로 채움)은 표시가 없으므로 이 이름으로 묶는다 */
export const TEMPLATE_KEY = "template";
/** 스티커 한 변 (px) */
export const STICKER_SIZE = 56;

export interface StickerGroup {
	key: string;
	blocks: Block[];
}

/** 블록이 어느 상태창(출처)에 속하나: 표시가 있으면 그 출처, 없으면 상태창 틀 */
export function stickerKeyOf(b: Block): string {
	return b.kind === "html" && isStatusPin(b) ? pinKey(b) : TEMPLATE_KEY;
}

/** 고정한 출처는 결과가 없어도 선택 순서를 지킨다. 틀이 있으면 항상 맨 앞이다. */
export function stickerGroups(blocks: readonly Block[], selected?: ReadonlySet<string>): StickerGroup[] {
	const byKey = new Map<string, Block[]>();
	if (selected?.size) {
		if (blocks.some((b) => stickerKeyOf(b) === TEMPLATE_KEY)) byKey.set(TEMPLATE_KEY, []);
		for (const key of selected) byKey.set(key, []);
	}
	for (const b of blocks) {
		const k = stickerKeyOf(b);
		if (!byKey.has(k)) byKey.set(k, []);
		byKey.get(k)!.push(b);
	}
	return [...byKey.entries()].map(([key, blocks]) => ({ key, blocks }));
}

/** 저장 키: 캐릭터마다 상태창마다 따로 (같은 "status"라도 캐릭터가 다르면 다른 스티커) */
export function stickerId(ownerId: string, key: string): string {
	return `${ownerId}|${key}`;
}

/** 이모지 칸에 쓴 글을 다듬는다: 앞뒤 공백을 빼고, 글자(그래핌) 4개까지. 비면 null */
export function cleanEmoji(text: string): string | null {
	const t = text.trim();
	if (!t) return null;
	const Seg = (Intl as unknown as { Segmenter?: new (l?: string, o?: { granularity: string }) => { segment(s: string): Iterable<{ segment: string }> } }).Segmenter;
	const parts = Seg ? [...new Seg(undefined, { granularity: "grapheme" }).segment(t)].map((s) => s.segment) : Array.from(t);
	return parts.slice(0, 4).join("");
}

/** 상태창 이름: 틀·기본 표시는 고정 이름, 정규식 출처는 그 정규식 이름, 그 밖은 표시 값의 뒷부분 */
export function stickerLabel(key: string, names: Record<string, string>, fallback: { status: string; template: string }): string {
	if (key === TEMPLATE_KEY) return fallback.template;
	if (key === "status") return fallback.status;
	return names[key] ?? key.replace(/^status:/, "");
}

export interface Pos {
	x: number;
	y: number;
}

/** 처음 자리: 오른쪽 끝에 위에서부터 차례로 */
export function defaultStickerPos(index: number, vw: number, vh: number): Pos {
	const gap = STICKER_SIZE + 12;
	const top = 72;
	const perCol = Math.max(1, Math.floor((vh - top - 16) / gap));
	const col = Math.floor(index / perCol);
	return { x: Math.max(8, vw - STICKER_SIZE - 16 - col * gap), y: top + (index % perCol) * gap };
}

/** 화면 안으로 (창 크기가 바뀌었거나 저장한 자리가 밖이면) */
export function clampStickerPos(p: Pos, vw: number, vh: number): Pos {
	return {
		x: Math.round(Math.min(Math.max(4, p.x), Math.max(4, vw - STICKER_SIZE - 4))),
		y: Math.round(Math.min(Math.max(4, p.y), Math.max(4, vh - STICKER_SIZE - 4))),
	};
}

export interface CardBox {
	x: number;
	/** 스티커 아래에 펼치면 위 끝, 위에 펼치면 null (아래 끝 bottom으로 붙인다 — 카드 높이를 몰라도 스티커에 붙게) */
	top: number | null;
	bottom: number | null;
	w: number;
	/** 펼친 카드가 쓸 수 있는 최대 높이 */
	maxH: number;
}

/**
 * 펼친 상태창 카드 자리: 스티커 아래(공간이 더 넓으면 위)에, 가로는 스티커에 맞추되 화면 안으로.
 * w: 원하는 너비 (화면보다 넓으면 줄인다)
 */
export function cardBox(sticker: Pos, w: number, vw: number, vh: number): CardBox {
	const margin = 8;
	const width = Math.min(w, vw - margin * 2);
	const below = vh - (sticker.y + STICKER_SIZE) - margin * 2;
	const above = sticker.y - margin * 2;
	// 스티커 가운데에 맞추고 화면 안으로
	const x = Math.min(Math.max(margin, sticker.x + STICKER_SIZE / 2 - width / 2), vw - width - margin);
	if (below >= 200 || below >= above) {
		return { x, top: sticker.y + STICKER_SIZE + margin, bottom: null, w: width, maxH: Math.max(80, below) };
	}
	return { x, top: null, bottom: vh - sticker.y + margin, w: width, maxH: Math.max(80, above) };
}
