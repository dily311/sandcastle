import { describe, expect, it } from "vitest";
import type { LibraryItemV1_Serialize as Item } from "$/lib/bindings";
import { memoriesOf, type Known } from "./memories";
import { loreOf, withLore } from "./lore";
import { lorePattern, splitLoreKeys } from "$/lib/loreKeys";

describe("기억을 아는 이", () => {
	it("그 자리에 없었어도 나중에 들은 사람은 아는 이다", () => {
		const fact = { id: "f", title: "바다에 가기로 했다", detail: "", originSeq: "3", storyDate: "", factKey: "sea", status: "ongoing", pinned: false, suppressed: false, witnessIds: ["me"] };
		const snapshot = (worldFacts: unknown[]) => ({ shortTermNotes: [], worldFacts, beliefs: [], characterMemories: [] }) as unknown as Known["snapshot"];
		const summaries = { episodes: [], arcs: [], arcBlocks: [] } as unknown as Known["summaries"];
		const known = [["me", [fact]], ["yuna", [fact]], ["minji", []]].map(([person, facts]) => ({ person, snapshot: snapshot(facts as unknown[]), summaries }) as Known);
		expect(memoriesOf(snapshot([fact]), known).map(m => m.who)).toEqual([["me", "yuna"]]);
	});
});

describe("로어북 항목", () => {
	it("keeps commas and slashes in classes starting with a literal ]", () => {
		const words = ["/[]a,]/", "/[^],]/", "/[]/,]/", "/[^]/,]/i", "plain"];
		expect(splitLoreKeys(words.join(", "))).toEqual(words);
	});
	it("정규식 안의 쉼표와 이스케이프 문자를 보존하고 일반 키워드도 함께 읽는다", () => {
		const words = ["A+B", "/항구|등대/", "/^pier\\d{1,3}$/i", "/a[,/]b/", "/시계\\/탑,종/g", "종소리"];
		expect(splitLoreKeys(" , " + words.join(", ") + ", ")).toEqual(words);
		expect(lorePattern("A+B")).toBeUndefined();
		expect(lorePattern(words[2])?.test("PIER12")).toBe(true);
		for (const key of ["//", "/a/ii", "/(/", "/a/x"]) expect(lorePattern(key)).toBeNull();
	});
	const book = (entries: unknown) => ({ dataJson: JSON.stringify({ name: "항구", entries }) }) as Item;
	it("파일마다 다른 이름을 읽고, 고쳐도 나머지는 그대로다", () => {
		const item = book({ 7: { uid: 7, key: ["등대"], comment: "등대", content: "하얗다", disable: true, order: 3 }, 8: { uid: 8, key: ["배"], content: "낡았다" } });
		expect(loreOf(item)[0]).toEqual({ name: "등대", keys: ["등대"], content: "하얗다", constant: false, enabled: false });
		const saved = JSON.parse(withLore(item, 0, { ...loreOf(item)[0], enabled: true }));
		expect(saved).toEqual({ name: "항구", entries: { 7: { uid: 7, key: ["등대"], comment: "등대", content: "하얗다", order: 3, constant: false, enabled: true }, 8: { uid: 8, key: ["배"], content: "낡았다" } } });
	});
	it("더하고 지운다", () => {
		const item = book([{ keys: ["배"], content: "낡았다" }]);
		const added = withLore(item, 1, { name: "종", keys: ["종소리"], content: "두 번 울린다", constant: true, enabled: true });
		expect(loreOf({ dataJson: added } as Item).map(l => l.name || l.keys[0])).toEqual(["배", "종"]);
		expect(loreOf({ dataJson: withLore(item, 0, null) } as Item)).toEqual([]);
	});
});
