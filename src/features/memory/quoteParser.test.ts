import { describe, expect, it } from "vitest";
import { parseDiaryQuotes } from "./quoteParser";

describe("parseDiaryQuotes", () => {
	it("returns plain text when no seq references exist", () => {
		expect(parseDiaryQuotes("Walked past the bookstore in the rain.")).toEqual([
			{ kind: "text", text: "Walked past the bookstore in the rain." },
		]);
	});

	it("parses quoted dialogue with [event seq: N] markers", () => {
		const segments = parseDiaryQuotes(
			'Yuna smiled and said "서점 앞에서 보자" [event seq: 4]. Later she added 「내일 5시에」 [event seq: 9]!',
		);
		expect(segments).toEqual([
			{ kind: "text", text: "Yuna smiled and said " },
			{ kind: "quote", quote: "서점 앞에서 보자", seq: 4, raw: '"서점 앞에서 보자" [event seq: 4]' },
			{ kind: "text", text: ". Later she added " },
			{ kind: "quote", quote: "내일 5시에", seq: 9, raw: "「내일 5시에」 [event seq: 9]" },
			{ kind: "text", text: "!" },
		]);
	});

	it("parses standalone [event seq: N], [seq: N], and [#N] tokens", () => {
		const segments = parseDiaryQuotes("Mentioned gift [event seq: 12] and umbrella [#3].");
		expect(segments).toEqual([
			{ kind: "text", text: "Mentioned gift " },
			{ kind: "quote", quote: null, seq: 12, raw: "[event seq: 12]" },
			{ kind: "text", text: " and umbrella " },
			{ kind: "quote", quote: null, seq: 3, raw: "[#3]" },
			{ kind: "text", text: "." },
		]);
	});
});
