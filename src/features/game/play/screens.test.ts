import { describe, expect, it } from "vitest";
import { DEFAULT_SCREEN, screenById, screenForTemplate } from "./screens";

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
