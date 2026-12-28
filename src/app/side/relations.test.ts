import { describe, expect, it } from "vitest";
import { requestOf, talksOf } from "$/pages/story/agentTalks.svelte";
import type { Memory } from "./memories";
import { relationsOf } from "./relations";

const memory = (id: string, kind: Memory["kind"], owner: string, text: string, detail = ""): Memory => ({ kind, id, title: "", text, editable: text, detail, who: [owner], seq: "1", date: "", pinned: false, hidden: false, over: false, group: "feelings", topic: "" });

describe("관계", () => {
	const people = [{ id: "y", name: "Yuna" }, { id: "m", name: "Minji" }, { id: "s", name: "Seo" }];
	it("서로를 떠올리는 기억으로 이어지고, 가장 새로운 감정이 선에 적힌다", () => {
		const ties = relationsOf(people, [
			memory("1", "character_memory", "y", "Minji kept the secret", "trust · calm"),
			memory("2", "character_memory", "m", "Yuna was late again", "annoyed"),
			memory("3", "character_belief", "s", "The shop closes at six"),
			memory("4", "world_fact", "y", "Yuna and Minji met"),
			memory("5", "character_memory", "stranger", "Yuna waved"),
		]);
		expect(ties).toHaveLength(1);
		expect(ties[0]).toMatchObject({ between: ["m", "y"], label: "trust" });
		expect(ties[0].memories.map(m => m.id)).toEqual(["1", "2"]);
	});
});
describe("에이전트에게 보내는 글", () => {
	it("기억, 앞선 대화, 질문의 차례이고, 길면 새것부터 남긴다", () => {
		expect(requestOf("누가 왔어?", [], [])).toBe("[Question]\n누가 왔어?");
		const long = Array.from({ length: 400 }, (_, i) => ({ own: i % 2 === 0, text: `${i}:${"가".repeat(60)}` }));
		const text = requestOf("그다음은?", long, ["- 비가 왔다"]);
		expect(text.indexOf("[Memories]")).toBeLessThan(text.indexOf("[Talk before this]"));
		expect(text).toContain("You: 399:");
		expect(text).not.toContain("Writer: 0:");
		expect(text.length).toBeLessThan(13_000);
	});
	it("깨진 대화는 비어 있는 것으로 읽는다", () => {
		expect(talksOf({ dataJson: "깨짐" })).toEqual([]);
		expect(talksOf({ dataJson: '{"talks":[{"own":true,"text":"안녕"},{"own":1},null]}' })).toEqual([{ own: true, text: "안녕" }]);
	});
});
