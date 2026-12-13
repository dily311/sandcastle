// 스레딕(Threadic) 표시 도우미: 판·제목 읽기, 스레드별 익명 ID 생성, >>N 앵커 조각내기
import type { SnsPost } from "$ipc/bindings";
import { postMeta } from "./feed.svelte";

export type ThreadicMeta = {
	title: string;
	board: string;
	anonymous: boolean;
};

export type ResToken = { kind: "text"; value: string } | { kind: "anchor"; value: string; target: number };

export function readThreadicMeta(post: SnsPost, fallbackBoard: string): ThreadicMeta {
	const m = postMeta(post);
	const rawTitle = typeof m.title === "string" ? m.title.trim() : "";
	const fallbackTitle = post.caption.trim().split(/\r?\n/)[0]?.slice(0, 48) ?? "";
	const rawBoard = typeof m.board === "string" ? m.board.trim() : "";
	return {
		title: rawTitle || fallbackTitle,
		board: rawBoard || fallbackBoard,
		anonymous: m.anonymous !== false,
	};
}

const ALPHABET = "0123456789abcdefghjkmnpqrstvwxyz";

/** 같은 스레드 안에서는 같은 작성자에게 일정한 6자리 익명 ID를 만든다 */
export function anonCode(postId: string, authorKey: string): string {
	let h = 2166136261;
	const src = `${postId}:${authorKey}`;
	for (let i = 0; i < src.length; i++) {
		h ^= src.charCodeAt(i);
		h = Math.imul(h, 16777619);
	}
	let out = "";
	let v = h >>> 0;
	for (let i = 0; i < 6; i++) {
		out += ALPHABET[v % ALPHABET.length];
		v = Math.floor(v / ALPHABET.length) + ((h >>> (i * 5)) & 31);
	}
	return out;
}

const ANCHOR_RE = />>(\d{1,4})/g;

export function tokenizeResText(text: string): ResToken[] {
	const out: ResToken[] = [];
	let last = 0;
	for (const m of text.matchAll(ANCHOR_RE)) {
		const idx = m.index ?? 0;
		if (idx > last) out.push({ kind: "text", value: text.slice(last, idx) });
		out.push({ kind: "anchor", value: m[0], target: Number(m[1]) });
		last = idx + m[0].length;
	}
	if (last < text.length) out.push({ kind: "text", value: text.slice(last) });
	return out;
}
