import { describe, expect, it, vi } from "vitest";

vi.mock("$shared/ipc/client", () => ({ call: vi.fn(), commands: {} }));
const { bubbles } = await import("./phone.svelte");

describe("bubbles with the HTML plugin", () => {
	const msg = "안녕\n<div style=\"color:red\">\n카드\n</div>\n진짜 <b>좋아</b>";

	it("keeps HTML as plain text when the plugin is off", () => {
		expect(bubbles(msg).map((l) => [l.kind, l.text])).toEqual([
			["text", "안녕"],
			["text", '<div style="color:red">'],
			["text", "카드"],
			["text", "</div>"],
			["text", "진짜 <b>좋아</b>"],
		]);
	});

	it("draws tag-led lines as a script-free card and inline tags inside the bubble", () => {
		expect(bubbles(msg, true)).toEqual([
			{ kind: "text", text: "안녕" },
			{ kind: "html", text: '<div style="color:red">\n카드\n</div>', scripts: false },
			{ kind: "text", text: "진짜 <b>좋아</b>", rich: true },
		]);
	});

	it("still treats fenced html as a scripted card", () => {
		expect(bubbles("```html\n<p>x</p>\n```", true)).toEqual([{ kind: "html", text: "<p>x</p>" }]);
	});
});
