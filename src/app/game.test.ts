import { beforeEach, describe, expect, it } from "vitest";
import { createGameLocal } from "./game.svelte";

const at = { eventUid: "e1", seq: "7", activeSwipe: 0, textHash: "h", textOffset: 12 };

describe("기기에 남는 게임 상태", () => {
	beforeEach(() => localStorage.clear());
	it("처음에는 스토리 화면과 VN이고, 고른 것은 앱을 다시 켜도 남는다", () => {
		const first = createGameLocal();
		expect([first.viewOf("s"), first.templateOf("s")]).toEqual(["story", "vn"]);
		first.show("s", "game");
		first.pick("s", "live");
		const again = createGameLocal();
		expect([again.viewOf("s"), again.templateOf("s"), again.viewOf("other")]).toEqual(["game", "live", "story"]);
	});
	it("페르소나마다 읽던 자리가 따로 있다", () => {
		createGameLocal().keepPosition("s", "me", at);
		const again = createGameLocal();
		expect(again.positionOf("s", "me")).toEqual(at);
		expect(again.positionOf("s", "you")).toBeNull();
		expect(again.positionOf("branch", "me")).toBeNull();
	});
	it("깨진 값은 버리고 나머지를 읽는다", () => {
		localStorage.setItem("sandcastle.game", JSON.stringify({ version: 1, view: { s: "game", x: 3 }, template: { s: "chess" }, resume: { a: { seq: 1 } } }));
		const local = createGameLocal();
		expect([local.viewOf("s"), local.viewOf("x"), local.templateOf("s")]).toEqual(["game", "story", "vn"]);
		localStorage.setItem("sandcastle.game", "{");
		expect(createGameLocal().viewOf("s")).toBe("story");
	});
});
