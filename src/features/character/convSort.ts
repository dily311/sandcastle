import { get } from "svelte/store";
import { _ } from "svelte-i18n";
import { lastAt, type Conversation } from "./library.svelte";
import { viewed } from "./viewed.svelte";

export type ConvSortBy = "viewed" | "recent" | "created" | "name" | "messages";

export const CONV_SORT_KEYS: ConvSortBy[] = ["viewed", "recent", "created", "name", "messages"];

const SORT_KEY_MAP: Record<ConvSortBy, string> = {
	viewed: "settings.chrome.sortRecent",
	recent: "settings.chrome.sortUpdated",
	created: "settings.chrome.sortCreated",
	name: "settings.chrome.sortName",
	messages: "settings.chrome.sortMessages",
};

export const CONV_SORT_LABEL: Record<ConvSortBy, string> = new Proxy({} as Record<ConvSortBy, string>, {
	get(_target, prop: string) {
		const key = SORT_KEY_MAP[prop as ConvSortBy];
		return key ? get(_)(key) : prop;
	},
});

export function isConvSortBy(v: unknown): v is ConvSortBy {
	return typeof v === "string" && (CONV_SORT_KEYS as string[]).includes(v);
}

const nameOrder = new Intl.Collator("ko");

/**
 * 대화 정렬 (공통: 사이드바·대화 목록·캐릭터 페이지). 새 배열을 돌려준다.
 * - desc=true(내림차순): 최근 본 순 / 최신 업데이트 / 최근 생성 / 이름 역순 / 메시지 많은 순
 * - desc=false(오름차순): 오래 전에 본 순 / 오래된 업데이트 / 오래된 생성 / 이름순(가→하) / 메시지 적은 순
 * - pinnedFirst: 즐겨찾기(고정)를 먼저
 * 정렬 열쇠는 대화마다 한 번만 구한다 — 비교마다 `viewed.at`(반응형)을 읽으면 대화 1500개에서 수십 ms (1-K-4, Q7)
 */
export function sortConversations(list: readonly Conversation[], sortBy: ConvSortBy, desc: boolean, pinnedFirst = false): Conversation[] {
	const seen = viewed.at;
	const rows = list.map((c) => {
		const last = lastAt(c);
		const k = sortBy === "viewed" ? (seen[c.id] ?? 0) : sortBy === "recent" ? last : sortBy === "created" ? c.createdAt : sortBy === "messages" ? c.messageCount : 0;
		return { c, k, last, pin: pinnedFirst && c.pinned ? 1 : 0 };
	});
	const sign = desc ? -1 : 1;
	rows.sort(
		(a, b) =>
			b.pin - a.pin ||
			sign * (sortBy === "name" ? nameOrder.compare(a.c.title, b.c.title) : a.k - b.k || (sortBy === "viewed" || sortBy === "messages" ? a.last - b.last : 0)),
	);
	return rows.map((r) => r.c);
}
