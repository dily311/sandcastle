import { describe, expect, it, vi } from "vitest";

vi.mock("./viewed.svelte", () => ({ viewed: { at: { b: 300, a: 100 } } }));
vi.mock("./library.svelte", () => ({ lastAt: (c: { lastMessageAt: number | null; updatedAt: number }) => c.lastMessageAt ?? c.updatedAt }));

const { sortConversations } = await import("./convSort");

const conv = (id: string, title: string, last: number, extra: Record<string, unknown> = {}) =>
	({ id, title, lastMessageAt: last, updatedAt: 0, createdAt: last, messageCount: 0, pinned: false, ...extra }) as never;
const ids = (list: { id: string }[]) => list.map((c) => c.id);

describe("sortConversations (1-K-4)", () => {
	const list = [conv("a", "다", 30, { messageCount: 5 }), conv("b", "가", 10, { messageCount: 5 }), conv("c", "나", 20, { pinned: true, messageCount: 1 })];
	it("최근 본 순: 본 시각, 없으면 뒤로 / 오름차순은 반대", () => {
		expect(ids(sortConversations(list, "viewed", true))).toEqual(["b", "a", "c"]);
		expect(ids(sortConversations(list, "viewed", false))).toEqual(["c", "a", "b"]);
	});
	it("업데이트·이름·메시지(같으면 최근 것) 순", () => {
		expect(ids(sortConversations(list, "recent", true))).toEqual(["a", "c", "b"]);
		expect(ids(sortConversations(list, "name", false))).toEqual(["b", "c", "a"]);
		expect(ids(sortConversations(list, "messages", true))).toEqual(["a", "b", "c"]);
	});
	it("고정 먼저, 원래 배열은 그대로", () => {
		expect(ids(sortConversations(list, "recent", true, true))).toEqual(["c", "a", "b"]);
		expect(ids(list)).toEqual(["a", "b", "c"]);
	});
});
