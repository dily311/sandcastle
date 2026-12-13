// X(구 트위터) 표시 도우미: 숫자 줄임, 해시태그·멘션 조각내기, meta 읽기
import type { SnsPost } from "$ipc/bindings";
import { postMeta } from "./feed.svelte";

export type XToken = { kind: "text" | "tag" | "mention"; value: string };

export type XQuoted = {
	author: string;
	handle: string;
	text: string;
};

export type XMeta = {
	reposts: number;
	reposted: boolean;
	views: number;
	bookmarked: boolean;
	verified: boolean;
	quoted: XQuoted | null;
};

export function readXMeta(post: SnsPost): XMeta {
	const m = postMeta(post);
	const rawQ = m.quoted && typeof m.quoted === "object" && !Array.isArray(m.quoted) ? (m.quoted as Record<string, unknown>) : null;
	const quoted: XQuoted | null =
		rawQ && typeof rawQ.text === "string" && rawQ.text.trim()
			? {
					author: typeof rawQ.author === "string" ? rawQ.author : "",
					handle: typeof rawQ.handle === "string" ? rawQ.handle.replace(/^@/, "") : "",
					text: rawQ.text.trim(),
				}
			: null;
	const reposts = Math.max(0, Number(m.reposts ?? 0) || 0);
	const viewsRaw = Number(m.views ?? 0) || 0;
	const views = viewsRaw > 0 ? viewsRaw : Math.max(post.likes, post.likes * 14 + reposts * 30);
	return {
		reposts,
		reposted: Boolean(m.reposted),
		views,
		bookmarked: Boolean(m.bookmarked),
		verified: Boolean(m.verified),
		quoted,
	};
}

/** 1234 -> "1.2K", 0 -> "" */
export function formatCompactCount(n: number): string {
	if (!Number.isFinite(n) || n <= 0) return "";
	if (n >= 1_000_000) return `${(n / 1_000_000).toFixed(n >= 10_000_000 ? 0 : 1).replace(/\.0$/, "")}M`;
	if (n >= 1_000) return `${(n / 1_000).toFixed(n >= 10_000 ? 0 : 1).replace(/\.0$/, "")}K`;
	return String(Math.floor(n));
}

const TOKEN_RE = /(#[\p{L}\p{N}_]+|@[A-Za-z0-9_.]+)/gu;

export function tokenizeXText(text: string): XToken[] {
	const out: XToken[] = [];
	let last = 0;
	for (const m of text.matchAll(TOKEN_RE)) {
		const idx = m.index ?? 0;
		if (idx > last) out.push({ kind: "text", value: text.slice(last, idx) });
		const value = m[0];
		out.push({ kind: value.startsWith("#") ? "tag" : "mention", value });
		last = idx + value.length;
	}
	if (last < text.length) out.push({ kind: "text", value: text.slice(last) });
	return out;
}
