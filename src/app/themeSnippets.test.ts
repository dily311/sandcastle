import { describe, expect, it } from "vitest";
import { compileDeclarations, readSnippets, snippetStyle } from "./themeSnippets";

describe("theme snippet declarations", () => {
	it("allows only bounded, canonical declarations and never accepts selectors or resources", () => {
		expect(compileDeclarations("color: #123456; border-radius: 8px; font-weight: bold;")).toBe("color:#123456;border-radius:8px;font-weight:bold");
		for (const raw of ["background: red", "background-image: url(https://example.com)", "@import 'a.css';", "color: red; }", "color: #123456 !important", "border-radius: 99999px", "display:none", "color: var(--x)", "color: \\75rl(foo)"]) expect(compileDeclarations(raw)).toBeNull();
	});
	it("filters invalid regions and respects order, individual enable and master disable", () => {
		const list = readSnippets([
			{ id: "1", name: "first", region: "message-name", enabled: true, source: "color: #123456" },
			{ id: "2", name: "off", region: "message-name", enabled: false, source: "color: #ffffff" },
			{ id: "3", name: "last", region: "message-name", enabled: true, source: "color: #000000" },
			{ id: "4", name: "bad", region: "body", enabled: true, source: "color: #abcdef" },
		]);
		expect(snippetStyle(list, "message-name", true)).toBe("color:#123456;color:#000000");
		expect(snippetStyle(list, "message-name", false)).toBe("");
		expect(list).toHaveLength(3);
	});
});
