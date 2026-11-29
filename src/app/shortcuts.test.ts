import { beforeEach, describe, expect, it } from "vitest";
import { ACTIONS, comboOf, displayKeys, shortcuts } from "./shortcuts.svelte";

const ev = (key: string, mods: Partial<Record<"ctrlKey" | "metaKey" | "altKey" | "shiftKey", boolean>> = {}) => ({ key, ctrlKey: false, metaKey: false, altKey: false, shiftKey: false, ...mods });

describe("단축키 (5-C-1)", () => {
	beforeEach(() => shortcuts.resetAll());

	it("눌린 키를 Mod 기준 글로 (Windows는 Ctrl, macOS는 ⌘)", () => {
		expect(comboOf(ev("k", { ctrlKey: true }), false)).toBe("Mod+K");
		expect(comboOf(ev("k", { metaKey: true }), true)).toBe("Mod+K");
		expect(comboOf(ev("ArrowLeft", { altKey: true }), false)).toBe("Alt+ArrowLeft");
		expect(comboOf(ev("?", { shiftKey: true }), false)).toBe("?"); // Shift로 만든 글자는 글자 그대로
		expect(comboOf(ev("Tab", { shiftKey: true }), false)).toBe("Shift+Tab");
		expect(comboOf(ev("Control", { ctrlKey: true }), false)).toBeNull();
		expect(displayKeys("Mod+Shift+ArrowLeft", false)).toEqual(["Ctrl", "Shift", "←"]);
	});

	it("기본 키가 서로 겹치지 않는다", () => {
		const all = ACTIONS.flatMap((a) => a.defaultKeys);
		expect(new Set(all).size).toBe(all.length);
		expect(new Set(ACTIONS.map((a) => a.id)).size).toBe(ACTIONS.length);
	});

	it("바꾼 키·되돌리기·충돌 찾기", () => {
		expect(shortcuts.keysOf("view.sidebar")).toEqual(["Mod+B"]);
		shortcuts.set("view.sidebar", ["Mod+Shift+B"]);
		expect(shortcuts.keysOf("view.sidebar")).toEqual(["Mod+Shift+B"]);
		expect(shortcuts.isDefault("view.sidebar")).toBe(false);
		expect(shortcuts.conflict("Mod+K")?.id).toBe("app.palette");
		expect(shortcuts.conflict("Mod+Shift+B", "view.sidebar")).toBeUndefined();
		shortcuts.reset("view.sidebar");
		expect(shortcuts.keysOf("view.sidebar")).toEqual(["Mod+B"]);
		shortcuts.set("nav.home", []);
		expect(shortcuts.keysOf("nav.home")).toEqual([]);
	});
});
