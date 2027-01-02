import { describe, expect, it } from "vitest";
import type { CardNodeV1 as Node } from "$/lib/bindings";
import { beatAt, beatsOf, hashOf, type Fits } from "./beats";
import { letters, unitsOf, type Voice } from "./vnParser";

const node = (kind: Node["kind"], text = "", props: Record<string, string> = {}, children: Node[] = []): Node => ({ kind, text, props, children });
const md = (text: string) => node("markdown", text);
const says = (name: string, text: string, mood = "") => node("speech", "", { name, personId: name, mood }, [md(text)]);
const upTo =
	(n: number): Fits =>
	text =>
		letters(text).length <= n;
const yuna: Voice = { personId: "y", name: "유나", mood: "" };

describe("대사 해석", () => {
	it("여러 사람의 대사를 합치지 않고 화자와 기분을 남긴다", () => {
		const units = unitsOf([md("문이 열렸다."), says("유나", "왔어?", "joy"), says("민지", "응.")], null);
		expect(units.map(u => [u.voice?.name ?? null, u.voice?.mood ?? null, u.text])).toEqual([
			[null, null, "문이 열렸다."],
			["유나", "joy", "왔어?"],
			["민지", "", "응."],
		]);
	});
	it("따옴표만으로 화자를 정하지 않는다", () => {
		expect(unitsOf([md("“왔어?” 하고 민지가 말했다.")], yuna)).toEqual([{ kind: "words", voice: yuna, text: "“왔어?” 하고 민지가 말했다." }]);
	});
	it("중첩 카드와 표는 한 칸으로 두고, 선택지는 대사가 아니다", () => {
		const box = node("box", "", {}, [node("row", "", {}, [node("text", "편지")])]);
		const units = unitsOf([box, md("| a | b |\n|---|---|\n| 1 | 2 |"), node("choice", "간다"), says("유나", "그래")], null);
		expect(units.map(u => u.kind)).toEqual(["card", "card", "words"]);
		expect(units[0].text).toBe("편지");
	});
	it("강조 표시는 벗기고 문단마다 나눈다", () => {
		expect(unitsOf([md("*웃는다.*\n\n**안녕**하고 말했다.")], null).map(u => u.text)).toEqual(["웃는다.", "안녕하고 말했다."]);
	});
});

describe("대사 나누기", () => {
	const text = "첫 문장이다. 두 번째 문장이다! 세 번째는 조금 더 긴 문장이다.";
	it("칸을 넘치면 문장 끝에서, 문장이 길면 띄어쓰기에서 나눈다", () => {
		expect(beatsOf(unitsOf([md("하나다. 둘이다. 셋이다.")], null), upTo(9)).map(b => b.text)).toEqual(["하나다. 둘이다.", "셋이다."]);
		expect(beatsOf(unitsOf([md("아주 긴 한 문장 하나")], null), upTo(6)).map(b => b.text)).toEqual(["아주 긴 한", "문장 하나"]);
		expect(beatsOf(unitsOf([md("띄어쓰기없는말")], null), upTo(3)).map(b => b.text)).toEqual(["띄어쓰", "기없는", "말"]);
	});
	it("칸 크기가 바뀌어도 저장한 자리의 글이 든 칸을 연다", () => {
		const units = unitsOf([says("유나", text), md("끝.")], null);
		const all = letters(units.map(u => u.text).join(""));
		const small = beatsOf(units, upTo(8));
		const large = beatsOf(units, upTo(30));
		for (const beat of small) {
			expect(all.slice(beat.at, beat.at + 2).join("")).toBe(letters(beat.text).slice(0, 2).join(""));
			const found = large[beatAt(large, beat.at)];
			expect(found.text).toContain(beat.text);
		}
	});
	it("여러 코드로 된 글자도 한 글자로 세고 나누지 않는다", () => {
		const beats = beatsOf(unitsOf([md("👨‍👩‍👧👍🏽가나")], null), upTo(2));
		expect(beats.map(b => [b.at, b.text])).toEqual([
			[0, "👨‍👩‍👧👍🏽"],
			[2, "가나"],
		]);
	});
	it("그림 뒤의 글은 그림과 다른 자리를 갖는다", () => {
		const beats = beatsOf(unitsOf([node("image", "", { label: "cg" }), md("뒤")], null), upTo(9));
		expect(beats.map(b => b.at)).toEqual([0, 1]);
		expect(beatAt(beats, 0)).toBe(0);
	});
	it("본문 해시는 엔진과 같은 SHA-256이다", async () => {
		expect(await hashOf("abc")).toBe("ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad");
	});
});
