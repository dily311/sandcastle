import { describe, expect, it } from "vitest";
import type { StoryLengthV1 as Length, StoryRecordV1_Serialize as Story } from "$/lib/bindings";
import { forksOf } from "./branches";

describe("이야기에서 보이는 분기", () => {
	const story = (id: string, parentId: string | null = null) => ({ id, parentId, createdAtMs: "0" }) as Story;
	const all = [story("a"), story("b", "a"), story("c", "a"), story("d", "b"), story("e", "a")];
	const lengths = new Map(([["a", 40, null], ["b", 30, 10], ["c", 12, 4], ["d", 31, 20], ["e", 41, 35]] as const).map(([storyId, entries, forkedAt]) => [storyId, { storyId, entries, forkedAt } as Length]));
	const from = (id: string) => forksOf(all.find(s => s.id === id)!, s => all.find(x => x.id === s.parentId), id => all.filter(s => s.parentId === id), lengths).map(f => [f.story.id, f.at, f.origin]);

	it("원래 이야기에서는 갈라진 이야기가 갈라진 번호에 있다", () => expect(from("a")).toEqual([["c", 4, false], ["b", 10, false], ["e", 35, false]]));
	it("분기에서는 물려받은 데까지의 분기와, 떠나온 이야기가 보인다", () => expect(from("b")).toEqual([["c", 4, false], ["a", 10, true], ["d", 20, false]]));
	it("분기의 분기에서는 떠나온 이야기가 차례로 보인다", () => expect(from("d")).toEqual([["c", 4, false], ["a", 10, true], ["b", 20, true]]));
});
