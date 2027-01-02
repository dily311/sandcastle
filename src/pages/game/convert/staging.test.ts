import { describe, expect, it } from "vitest";
import { cueAt } from "../vn/direction";
import { handmade, isMade, linesOf, stageFrom, standing, withCue } from "./staging";

const mark = { textHash: "h", activeSwipe: 1 };
const cafe = { blobSha256: "a".repeat(64), label: "카페" };
const person = (expression: string) => ({ personId: "y", name: "유나", expression, position: "left" });
const lines = linesOf([
	{ kind: "words", voice: null, text: "하나다." },
	{ kind: "words", voice: null, text: "둘이다." },
]);

describe("연출 저장", () => {
	it("줄 번호를 글자 자리로 바꾸고, 없는 배경과 줄은 버린다", () => {
		expect(lines.map(l => l.at)).toEqual([0, 4]);
		const made = stageFrom([{ line: 1, background: "카페", people: [person("joy")], cut: true }, { line: 0, background: "바다", people: null, cut: false }, { line: 9, background: "카페", people: null, cut: false }], lines, mark, null, {}, { 카페: cafe });
		expect(made).toMatchObject({ version: 1, textHash: "h", swipe: 1 });
		expect(made.cues).toEqual([{ textOffset: 0, transition: "fade" }, { textOffset: 4, background: cafe, characters: [person("joy")], transition: "cut" }]);
		expect(isMade(made)).toBe(true);
	});
	it("앞 메시지가 끝난 모습에서 시작한다", () => {
		const first = stageFrom([{ line: 1, background: "카페", people: [person("joy")], cut: false }], lines, mark, null, {}, { 카페: cafe });
		const next = stageFrom([], lines, mark, null, standing(first, {}), {});
		expect(cueAt(next, 0)).toMatchObject({ background: cafe, characters: [person("joy")] });
	});
	it("직접 고친 것은 다시 변환해도 남고, 변환을 지워도 남는다", () => {
		const hand = withCue(null, mark, 4, { background: cafe })!;
		expect(isMade(hand)).toBe(false);
		const again = stageFrom([{ line: 0, background: null, people: [person("joy")], cut: false }, { line: 1, background: null, people: [person("sad")], cut: false }], lines, mark, hand, {}, {});
		expect(again.cues.map(c => [c.textOffset, c.locked ?? false])).toEqual([[0, false], [4, true]]);
		expect(again.cues[1].background).toEqual(cafe);
		expect(handmade(again, mark)?.cues).toHaveLength(1);
		expect(withCue(hand, mark, 4, null)).toBeNull();
	});
});
