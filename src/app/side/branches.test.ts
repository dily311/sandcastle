import { describe, expect, it } from "vitest";
import type { StoryRecordV1_Serialize as Story } from "$/lib/bindings";
import { lanesOf, rowsOf } from "./branches";

const story = (id: string, createdAtMs = "0") => ({ id, createdAtMs }) as Story;
const length = (storyId: string, entries: number, forkedAt: number | null) => [storyId, { storyId, entries, forkedAt }] as const;

describe("분기 그래프", () => {
	it("갈라진 메시지에서 옆 줄로 나가고, 일이 있는 줄만 남는다", () => {
		const children: Record<string, Story[]> = { a: [story("late"), story("early")], early: [story("deep")] };
		const lanes = lanesOf(story("a"), id => children[id] ?? [], new Map([length("a", 40, null), length("late", 30, 20), length("early", 5, 5), length("deep", 9, 3)]));
		expect(lanes.map(l => [l.story.id, l.parent, l.start, l.end])).toEqual([
			["a", null, 1, 40],
			["early", 0, 5, 5.5],
			["deep", 0, 3, 9],
			["late", 0, 20, 30],
		]);
		expect(rowsOf(lanes)).toEqual([1, 3, 5, 5.5, 9, 20, 30, 40]);
	});
});
