import { describe, expect, it } from "vitest";
import type { EventRecordV1_Serialize as StoryEvent } from "$/lib/bindings";
import { blocksOf } from "./blocks";

const events = (...all: [channel: string, body?: string][]) => all.map(([channel, body = "x"], i) => ({ seq: String(i + 1), channel, body }) as StoryEvent);
const outline = (list: StoryEvent[], startsAt = (_: number) => false) => blocksOf(list, startsAt).map(b => (b.talk ? `${b.talk.kind} ${b.talk.room} ${b.talk.events.length}` : b.seq));

describe("본문의 문자", () => {
	it("장면 사이에서 나눈 문자를 대화방마다 한 줄로 묶는다", () => {
		expect(outline(events(["scene"], ["dm:a"], ["dm:b"], ["dm:a"], ["scene"], ["dm:a"]))).toEqual(["1", "messages dm:a 2", "messages dm:b 1", "5", "messages dm:a 1"]);
	});
	it("통화는 문자와 따로 세고, 통화 시간은 그 통화에 넣는다", () => {
		expect(outline(events(["dm:a"], ["call:a"], ["call:a"], ["dm:a", "<call>3:12</call>"]))).toEqual(["messages dm:a 1", "call dm:a 3"]);
	});
	it("챕터를 넘어 묶지 않는다", () => {
		expect(outline(events(["dm:a"], ["dm:a"], ["dm:a"]), i => i === 2)).toEqual(["messages dm:a 2", "messages dm:a 1"]);
	});
});
