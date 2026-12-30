import { describe, expect, it } from "vitest";
import type { LibraryItemV1_Serialize as Item } from "$/lib/bindings";
import { atTimes, freshBlock, readOverrides, readPreset, timesOf, writePreset } from "./presets";
import { regroup, scriptsOf } from "./regexes";

describe("프리셋", () => {
	const data = JSON.stringify({ prompts: [{ identifier: "a", name: "가", content: "1" }, { identifier: "b", content: "2" }], promptOrder: ["b", "chatHistory"], temperature: 0.7, other: { kept: true } });

	it("순서에 없는 블록은 보내지 않으므로 꺼진 것으로 보인다", () => {
		expect(readPreset(data).blocks.map(b => [b.identifier, b.enabled])).toEqual([["b", true], ["chatHistory", true], ["a", false]]);
	});
	it("고쳐 써도 모르는 값은 남는다", () => {
		const { blocks, options } = readPreset(data);
		const written = JSON.parse(writePreset(data, blocks, { ...options, topP: 0.9 }, {}));
		expect(written).toMatchObject({ other: { kept: true }, temperature: 0.7, topP: 0.9, promptOrder: ["b", "chatHistory", "a"] });
		expect(readPreset(JSON.stringify(written)).blocks).toEqual(blocks);
	});
	it("따로 정한 유틸 프롬프트만 적는다", () => {
		const written = writePreset("{}", [], readPreset("{}").options, { variables: { on: false, text: " " }, cards: { on: true }, regenerateReply: { text: "짧게" } });
		expect(readOverrides(written)).toEqual({ variables: { on: false }, regenerateReply: { text: "짧게" } });
		expect(writePreset(written, [], readPreset(written).options, {})).not.toContain("utilityPrompts");
	});
	it("블록을 언제 보낼지 SillyTavern의 말로 적고, 모두 고르거나 모두 빼면 항상이다", () => {
		const block = readPreset(JSON.stringify({ prompts: [{ identifier: "a", injection_trigger: ["swipe", "quiet"] }] })).blocks[0];
		expect(timesOf(block)).toEqual(["again"]);
		const more = atTimes(block, "continue");
		expect(more).toEqual(["continue", "regenerate", "swipe", "quiet"]);
		expect(atTimes({ ...block, injectionTrigger: ["continue"] }, "continue")).toEqual([]);
		let one = freshBlock("새 블록");
		for (const time of ["send", "again", "ghostwrite", "continue"] as const) one = { ...one, injectionTrigger: atTimes(one, time) };
		expect(one.injectionTrigger).toEqual([]);
	});
	it("읽지 못하는 프리셋은 비어 보인다", () => expect(readPreset("{").blocks).toEqual([]));
});

describe("정규식 묶음", () => {
	const item = (id: string, ...names: string[]) => ({ id, dataJson: JSON.stringify(names.map(scriptName => ({ scriptName, placement: [2] }))) }) as Item;
	const items = [item("x", "1", "2"), item("y", "3")];
	const rows = items.flatMap(i => scriptsOf(i).map(script => ({ item: i, script })));
	const result = (next: typeof rows) => regroup(items, next).map(g => [g.item.id, g.scripts.map(s => s.scriptName)]);

	it("SillyTavern의 번호를 읽는다", () => expect(rows[0].script.placement).toEqual(["ai_output"]));
	it("같은 항목 안에서 옮기면 그 항목만 바뀐다", () => expect(result([rows[1], rows[0], rows[2]])).toEqual([["x", ["2", "1"]]]));
	it("다른 항목 뒤로 옮겨도 보이는 순서대로 저장된다", () => {
		const saved = new Map(items.map(i => [i.id, scriptsOf(i).map(s => s.scriptName)]));
		for (const [id, names] of result([rows[0], rows[2], rows[1]])) saved.set(id as string, names as string[]);
		expect([...saved.values()].flat()).toEqual(["1", "3", "2"]);
	});
	it("바뀌지 않았으면 저장하지 않는다", () => expect(result(rows)).toEqual([]));
});
