import { allowThemeSnippets, appearanceReady, applyAppearance, effectiveMessageLook, effectiveNoticePlace, effectiveTextLook, setOwnThemes, wearForStory } from "./appearance.svelte";
import { createMockTransport } from "$/lib/ipc/mockTransport";
import { describe, expect, it } from "vitest";
import { contrast, cssOf, hardToRead, themeFrom, themeOf } from "./themes";

const item = (id: string, light: unknown) => ({ id, dataJson: JSON.stringify({ light, dark: {} }) });

describe("내 테마", () => {
	it("아는 이름의 색만 스타일이 된다", () => {
		const css = cssOf([item("t1", { "bg-main": "#FFFFFF", "bg-active": "red;} body{display:none", evil: "#000000" }), item('x"]{}', { "bg-main": "#FFFFFF" })]);
		expect(css).toMatch(/^\[data-theme="t1"\]\{color-scheme:light;.*--color-main:#FFFFFF;/);
		expect(css).not.toMatch(/display|evil|x"\]/);
		expect(themeOf({ dataJson: "깨짐" })).toEqual({ light: {}, dark: {}, bubbles: false });
	});
	it("파일에서 읽을 때 테마가 아니면 받지 않는다", () => {
		const file = JSON.stringify({ name: " 바다 ", light: { "bg-main": "#123456" }, dark: {}, bubbles: true });
		expect(themeFrom(file)).toMatchObject({ name: "바다", theme: { light: { "bg-main": "#123456" }, bubbles: true } });
		for (const other of ["깨짐", "[]", '{"prompts":[]}', '{"light":{"bg-main":"red"}}']) expect(themeFrom(other)).toBeNull();
	});
	it("글과 바탕이 가까우면 알린다", () => {
		expect(contrast("#000000", "#FFFFFF")).toBeCloseTo(21);
		expect(hardToRead({ "text-primary": "#777777", "bg-main": "#888888", "text-secondary": "#000000", "bg-sunken": "#FFFFFF" })).toEqual([["text-primary", "bg-main"]]);
	});

	it("inherits each look field and only uses validated explicit theme values", () => {
		const overrides = { message: { style: "card", characterFace: "portrait", personaFace: "bad" }, noticePlace: "top_left", textSize: 135 };
		const theme = themeOf({ dataJson: JSON.stringify({ light: {}, dark: {}, bubbles: true, appearance: overrides }) });
		expect(theme.appearance).toEqual({ message: { style: "card", characterFace: "portrait" }, noticePlace: "top_left", textSize: 135 });
		expect(themeOf({ dataJson: JSON.stringify({ appearance: { message: { style: "hide" }, noticePlace: "bad", textSize: 999 } }) }).appearance).toBeUndefined();
		expect(themeOf({ dataJson: JSON.stringify({ light: {}, dark: {}, bubbles: true }) }).appearance).toBeUndefined();
	});

	it("resolves app theme, story theme, disguise and removed theme independently", async () => {
		const transport = createMockTransport();
		const original = await transport.commands.appSettingsGetV1();
		const settings = { ...original, theme: "theme-app", messageLook: { ...original.messageLook, style: "plain" as const }, textLook: { ...original.textLook, size: 110 } };
		const appearance = { ...settings, messages: settings.messageLook.style, names: settings.messageLook.names, speech: settings.messageLook.speech };
		const themeItem = (id: string, appearance: unknown) => ({ id, name: id, dataJson: JSON.stringify({ light: {}, dark: {}, appearance }) });
		setOwnThemes([themeItem("theme-app", { message: { style: "card", characterFace: "portrait" }, textSize: 130, noticePlace: "top_left" }), themeItem("theme-story", { message: { style: "bubble" }, textSize: 140, noticePlace: "top_right" })]);
		try {
			applyAppearance(appearance);
			await appearanceReady();
			expect(effectiveMessageLook(settings)).toMatchObject({ style: "card", characterFace: "portrait" });
			expect(effectiveTextLook(settings.textLook).size).toBe(130);
			expect(effectiveNoticePlace(settings)).toBe("top_left");
			allowThemeSnippets(false);
			await appearanceReady();
			expect(document.documentElement).not.toHaveAttribute("data-custom-snippets");
			allowThemeSnippets(true);
			await appearanceReady();
			expect(document.documentElement).toHaveAttribute("data-custom-snippets");
			wearForStory("theme-story");
			await appearanceReady();
			expect(effectiveMessageLook(settings)).toMatchObject({ style: "bubble", characterFace: settings.messageLook.characterFace });
			expect(effectiveTextLook(settings.textLook).size).toBe(140);
			expect(effectiveNoticePlace(settings)).toBe("top_left");
			applyAppearance({ ...appearance, disguised: true });
			await appearanceReady();
			expect(effectiveMessageLook(settings)?.style).toBe("theme");
			expect(effectiveTextLook(settings.textLook).size).toBe(110);
			expect(effectiveNoticePlace(settings)).toBe(settings.noticePlace);
			expect(document.documentElement).not.toHaveAttribute("data-custom-snippets");
			wearForStory(null);
			applyAppearance(appearance);
			setOwnThemes([]);
			await appearanceReady();
			expect(effectiveMessageLook(settings)?.style).toBe("plain");
			expect(effectiveTextLook(settings.textLook).size).toBe(110);
		} finally {
			wearForStory(null);
			setOwnThemes([]);
		}
	});

	it("emits only scoped selectors and disables snippets from imported themes", () => {
		const source = JSON.stringify({ light: { "bg-main": "#ffffff" }, dark: {}, snippetsEnabled: true, snippets: [{ id: "1", name: "safe", region: "message-name", enabled: true, source: "color: #123456" }] });
		expect(cssOf([{ id: "t1", dataJson: source }])).toContain(':root[data-theme="t1"][data-custom-snippets] [data-part="messages"] [data-part="message-name"]{color:#123456}');
		expect(themeFrom(source)?.theme).toMatchObject({ snippetsEnabled: false, snippets: [{ enabled: false }] });
	});
});
