// 상태창을 어디에 어떻게 보이나 (5-F-4-2, ADR-029 → 스티커, 사용자 요청) — 이 기기에만(localStorage), 동기화하지 않는다.
// 데이터(변수·메시지)와 섞지 않는다: 여기에는 "어디에 어떻게 보이나"와 스티커 모양만.
// 스티커 그림은 앱 갤러리에 올린 이 기기의 파일 경로라 같이 이 기기에만 둔다.
import type { Pos, StickerLook } from "./sticker";

const KEY = "sc.status.sticker";
/** 예전 띄운 창·채팅방 위 줄 설정 (스티커로 바뀌며 지움) */
const OLD_KEY = "sc.status.view";

export interface CardSize {
	w: number;
	h: number;
}

interface Saved {
	/** 상태창을 패널 대신 채팅 화면 위 스티커로 (데스크톱·Android 같게) */
	stickers: boolean;
	/** 스티커 자리 (stickerId 키) */
	pos: Record<string, Pos>;
	/** 펼쳐 둔 스티커 (stickerId 키) */
	open: Record<string, boolean>;
	/** 펼친 카드 크기 (데스크톱에서 모서리로 바꾼 것, stickerId 키) */
	size: Record<string, CardSize>;
	/** 스티커 모양 (stickerId 키). 없으면 기본 이모지 */
	looks: Record<string, StickerLook>;
}

const DEFAULTS: Saved = { stickers: false, pos: {}, open: {}, size: {}, looks: {} };

function load(): Saved {
	try {
		localStorage.removeItem(OLD_KEY);
		const raw = localStorage.getItem(KEY);
		const parsed = raw ? (JSON.parse(raw) as Partial<Saved>) : {};
		return {
			stickers: !!parsed.stickers,
			pos: parsed.pos ?? {},
			open: parsed.open ?? {},
			size: parsed.size ?? {},
			looks: parsed.looks ?? {},
		};
	} catch {
		return { ...DEFAULTS };
	}
}

class StatusView {
	#s = $state<Saved>(load());

	get stickers() {
		return this.#s.stickers;
	}
	setStickers(on: boolean) {
		this.#save({ stickers: on });
	}
	pos(id: string): Pos | null {
		return this.#s.pos[id] ?? null;
	}
	setPos(id: string, p: Pos) {
		this.#save({ pos: { ...this.#s.pos, [id]: p } });
	}
	isOpen(id: string): boolean {
		return !!this.#s.open[id];
	}
	setOpen(id: string, open: boolean) {
		const next = { ...this.#s.open };
		if (open) next[id] = true;
		else delete next[id];
		this.#save({ open: next });
	}
	size(id: string): CardSize | null {
		return this.#s.size[id] ?? null;
	}
	setSize(id: string, size: CardSize) {
		this.#save({ size: { ...this.#s.size, [id]: size } });
	}
	look(id: string): StickerLook | null {
		return this.#s.looks[id] ?? null;
	}
	/** null = 기본 모양으로 */
	setLook(id: string, look: StickerLook | null) {
		const next = { ...this.#s.looks };
		if (look) next[id] = look;
		else delete next[id];
		this.#save({ looks: next });
	}
	#save(patch: Partial<Saved>) {
		this.#s = { ...this.#s, ...patch };
		try {
			localStorage.setItem(KEY, JSON.stringify(this.#s));
		} catch {
			/* 저장 실패는 무시 (이번 실행 동안만) */
		}
	}
}

export const statusView = new StatusView();
