import { describe, expect, it } from "vitest";
import type { PersonRecordV1_Serialize as Person } from "$/lib/bindings";
import { partsOf, taglineOf } from "./profile";

const person = (notes: string, description = "") => ({ cardJson: JSON.stringify({ description }), metaJson: JSON.stringify({ creator_notes: notes }) }) as Person;

describe("캐릭터 소개", () => {
	it("짧은 소개는 제작자의 말 첫 줄이고, 없으면 설명에서 고른다", () => {
		expect(taglineOf(person("**등대** 직원\n\n긴 소개"))).toBe("등대 직원");
		expect(taglineOf(person("", `우체국에서 일한다. ${"편지를 모은다. ".repeat(20)}`))).toBe("우체국에서 일한다.");
		expect(taglineOf(person(""))).toBe("");
	});
	it("제목으로 나눈다. 빈 부분은 없앤다", () => {
		expect(partsOf("처음\n# 말투\n짧다\n## 빈 곳\n")).toEqual([
			{ title: "", text: "처음" },
			{ title: "말투", text: "짧다" },
		]);
		expect(partsOf("")).toEqual([]);
	});
});
