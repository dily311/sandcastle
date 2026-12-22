import { describe, expect, it } from "vitest";
import type { ChapterMarkerV1 as Chapter, EventRecordV1_Serialize as StoryEvent, LibraryItemV1_Serialize as Item } from "$/lib/bindings";
import { memoriesOf, type Known } from "./memories";
import { loreOf, withLore } from "./lore";
import { sectionsOf } from "./moments";

const MINUTE = 60_000;
const event = (seq: number, minute: number, more: Partial<StoryEvent> = {}) => ({ seq: String(seq), atMs: String(minute * MINUTE), channel: "scene", kind: "assistant", actorId: "yuna", actorName: "Yuna", body: `말 ${seq}`, ...more }) as StoryEvent;
const chapter = (seq: number, afterSeq: number, title: string) => ({ seq: String(seq), afterSeq: String(afterSeq), title }) as Chapter;

describe("목차", () => {
	it("메시지마다 이야기 전체의 번호가 붙고, 기록용 사건은 세지 않는다", () => {
		const [all] = sectionsOf([event(1, 0), event(2, 1, { kind: "variables" }), event(3, 2, { body: "**다음 날**" }), event(5, 3, { channel: "dm:a" })], []);
		expect(all.entries.map(e => [e.number, e.seq, e.words, e.channel])).toEqual([
			[1, "1", "말 1", "scene"],
			[2, "3", "다음 날", "scene"],
			[3, "5", "말 5", "dm:a"],
		]);
	});
	it("나중에 만든 챕터도 시작하는 자리에서 나뉜다", () => {
		const sections = sectionsOf([event(1, 0), event(2, 1), event(3, 2), event(9, 2, { kind: "chapter" })], [chapter(9, 2, "바다")]);
		expect(sections.map(s => [s.seq, s.title, s.finished, s.entries.map(e => [e.number, e.seq])])).toEqual([
			["0", "", true, [[1, "1"], [2, "2"]]],
			["9", "바다", false, [[3, "3"]]],
		]);
		expect(sectionsOf([event(1, 0)], [chapter(2, 0, "처음부터")]).map(s => s.title)).toEqual(["처음부터"]);
	});
});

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
