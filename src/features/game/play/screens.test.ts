import { describe, expect, it } from "vitest";
import { DEFAULT_SCREEN, screenById, screenForSession, screenForTemplate, screensFor } from "./screens";
import { effectiveCaps } from "../editor/editorCaps";

const all = effectiveCaps(null, null);
const dialogue = effectiveCaps({ map: false, location: false, time: false }, null);

describe("게임 화면 레지스트리 (4-B-2)", () => {
	it("템플릿의 기본 화면, 모르는 템플릿·화면은 비주얼노벨", () => {
		expect(screenForTemplate("dating-sim").id).toBe("visual-novel");
		expect(screenForTemplate("dialogue").id).toBe("chat");
		expect(screenForTemplate("unknown").id).toBe(DEFAULT_SCREEN);
		expect(screenForTemplate(null).id).toBe(DEFAULT_SCREEN);
		expect(screenById("nope").id).toBe(DEFAULT_SCREEN);
	});
	it("화면 전용 패널 탭을 함께 준다 (비주얼노벨 테마)", () => {
		expect(screenById("visual-novel").panelTabs.map((t) => t.id)).toEqual(["theme"]);
	});
});

describe("플레이별 화면 고르기 (4-B-3)", () => {
	it("게임이 쓰는 기능을 모두 그리는 화면만 고를 수 있다", () => {
		expect(screensFor(all).map((s) => s.id)).toEqual(["visual-novel"]);
		expect(screensFor(dialogue).map((s) => s.id)).toEqual(["visual-novel", "chat"]);
		// Dating Sim이라도 게임 설정에서 지도·장소·시간을 끄면 대화 화면으로 열 수 있다
		expect(screensFor(effectiveCaps(null, { map: false, location: false, time: false })).map((s) => s.id)).toContain("chat");
	});
	it("고른 화면이 맞으면 그것, 안 맞거나 없으면 템플릿의 기본 화면", () => {
		expect(screenForSession("visual-novel", "dialogue", dialogue).id).toBe("visual-novel");
		expect(screenForSession(null, "dialogue", dialogue).id).toBe("chat");
		expect(screenForSession("chat", "dating-sim", all).id).toBe("visual-novel");
		// 없어진 화면(2D 지도 `rpg`)을 골라 둔 세션도 템플릿의 기본 화면으로 연다
		expect(screenForSession("rpg", "dating-sim", all).id).toBe("visual-novel");
		expect(screenForSession("gone", "dialogue", dialogue).id).toBe("chat");
	});
});
