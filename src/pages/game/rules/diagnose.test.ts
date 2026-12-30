import { describe, expect, it } from "vitest";
import type { Condition, GameMeta, GameVariable } from "../meta/gameMeta";
import { diagnose, possible } from "./diagnose";
import { romance } from "./templates";

const love: GameVariable = { key: "호감도", type: "number", initial: "0", min: 0, max: 100, show: "status", visibility: "public" };
const bag: GameVariable = { key: "가방", type: "list", initial: '["열쇠"]', show: "bag", visibility: "private" };
const at = (variable: string, op: Condition["op"], value: number | string): Condition => ({ variable, op, value });
const scene = (id: string, more: Partial<GameMeta["scenes"][number]> = {}) => ({ id, title: id, place: null, when: [], brief: "", next: [], ...more });
const game = (more: Partial<GameMeta>): GameMeta => ({ variables: [love, bag], scenes: [], endings: [], backgrounds: {}, placeAliases: {}, placeBgmCues: {}, ...more });
const told = (made: GameMeta) => diagnose(made, ["rain"]).map(f => [f.kind, f.name, f.about].filter(Boolean).join(" "));

describe("진단", () => {
	it("범위를 벗어나거나 서로 어긋난 조건은 어떤 값으로도 맞지 않는다", () => {
		expect(possible([at("호감도", ">=", 100)], [love])).toBe(true);
		expect(possible([at("호감도", ">=", 101)], [love])).toBe(false);
		expect(possible([at("호감도", ">=", 50), at("호감도", "<=", 40)], [love])).toBe(false);
		expect(possible([at("가방", ">=", 1)], [bag])).toBe(false);
		expect(possible([at("가방", "has", "반지"), at("호감도", "==", 3)], [love, bag])).toBe(true);
	});
	it("닿을 수 없는 장면, 없는 다음 장면과 변수를 찾는다", () => {
		const scenes = [scene("시작", { next: [{ sceneId: "둘째", when: [at("호감도", ">=", 10)] }] }), scene("둘째", { next: [{ sceneId: "지운 장면", when: [] }] }), scene("외딴 장면", { when: [at("없는 값", ">=", 1)], bgmCue: "snow" })];
		expect(told(game({ scenes }))).toEqual(["noNext 둘째 지운 장면", "unknown 외딴 장면 없는 값", "unreachable 외딴 장면", "noExit 외딴 장면", "sceneMusic 외딴 장면 snow"]);
	});
	it("조건이 없거나 앞선 엔딩에 가려진 엔딩을 찾는다", () => {
		const endings = [
			{ id: "a", title: "친구", when: [at("호감도", ">=", 30)], order: 0 },
			{ id: "b", title: "연인", when: [at("호감도", ">=", 80)], order: 1 },
			{ id: "c", title: "빈 엔딩", when: [], order: 2 },
		];
		expect(told(game({ endings }))).toEqual(["endingOpen 빈 엔딩", "endingHidden 연인 친구"]);
	});
	it("AI에게 알리지 않는 값에 걸린 조건은 저절로 풀리지 않는다고 알린다", () => {
		const secret = { ...love, visibility: "system" as const };
		expect(told(game({ variables: [secret], endings: [{ id: "a", title: "끝", when: [at("호감도", ">=", 1)], order: 0 }] }))).toEqual(["stuck 끝 호감도"]);
	});
	it("연애 시뮬레이션 틀에는 고칠 것이 없다", () => {
		expect(diagnose(romance(), []).filter(f => f.kind !== "noExit")).toEqual([]);
	});
});
