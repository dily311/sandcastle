import { describe, expect, it } from "vitest";
import { contrast, cssOf, hardToRead, themeFrom, themeOf } from "./themes";

const item = (id: string, light: unknown) => ({ id, dataJson: JSON.stringify({ light, dark: {} }) });

describe("내 테마", () => {
	it("아는 이름의 색만 스타일이 된다", () => {
		const css = cssOf([item("t1", { "bg-main": "#FFFFFF", "bg-hover": "red;} body{display:none", evil: "#000000" }), item('x"]{}', { "bg-main": "#FFFFFF" })]);
		expect(css).toContain('[data-theme="t1"][data-mode="light"]{--bg-chat:var(--bg-main);--bg-main:#FFFFFF;');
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
});
