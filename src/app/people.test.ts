import { describe, expect, it } from "vitest";
import { latestBanner } from "./people";
import { lastWords } from "./side/moments";

describe("대화 표지와 마지막 글", () => {
	it("가장 최근 챕터의 목차 이미지를 고른다", () => {
		const story = (banners: Record<string, string>) => ({ metaJson: JSON.stringify({ chapters: { banners } }) });
		expect(latestBanner(story({ "0": "처음", "9": "아홉", "10": "열" }))).toBe("열");
		expect(latestBanner(story({}))).toBeNull();
	});
	it("마지막 줄을 표시 없이 보이고, 길면 마지막 문장만 보인다", () => {
		expect(lastWords("비가 왔다.\n\n“또 *돌아왔어요*. 세 번째예요.”")).toBe("“또 돌아왔어요. 세 번째예요.”");
		expect(lastWords(`${"길을 걸었다. ".repeat(30)}등대가 보였다.`)).toBe("등대가 보였다.");
		expect(lastWords("")).toBe("");
	});
});
