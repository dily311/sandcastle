import { describe, expect, it } from "vitest";
import { changeActivity, varFlows } from "./flow";

const m = (id: string, varChanges?: { key: string; from: string | null; to: string }[]) => ({ id, meta: varChanges ? { varChanges } : {} });

describe("변수 흐름 (M58)", () => {
	const msgs = [
		m("a"),
		m("b", [{ key: "hp", from: "10", to: "8" }, { key: "mood", from: null, to: "기쁨" }]),
		m("c"),
		m("d", [{ key: "hp", from: "8", to: "12" }]),
		m("e", [{ key: "hp", from: "12", to: "3" }, { key: "mood", from: "기쁨", to: "슬픔" }]),
	];
	it("변수마다 메시지 번호·값 순서, 많이 바뀐 것부터", () => {
		const [hp, mood] = varFlows(msgs);
		expect(hp.key).toBe("hp");
		expect(hp.points.map((p) => [p.no, p.to])).toEqual([[2, "8"], [4, "12"], [5, "3"]]);
		expect(hp.points[0].messageId).toBe("b");
		expect(mood.key).toBe("mood");
	});
	it("숫자 변수는 시작 값까지 넣어 최소·최대·변화량", () => {
		const hp = varFlows(msgs)[0];
		expect(hp).toMatchObject({ numeric: true, start: "10", last: "3", min: 3, max: 12, delta: -7 });
	});
	it("글자 변수는 숫자 통계 없음", () => {
		const mood = varFlows(msgs)[1];
		expect(mood).toMatchObject({ numeric: false, start: null, last: "슬픔", min: null, max: null, delta: null });
	});
	it("메시지마다 바뀐 수", () => {
		expect(changeActivity(msgs)).toEqual([0, 2, 0, 1, 2]);
	});
	it("바뀐 것이 없으면 빈 목록", () => {
		expect(varFlows([m("a"), m("b")])).toEqual([]);
	});
});
