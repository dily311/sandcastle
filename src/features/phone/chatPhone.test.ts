import { describe, expect, it } from "vitest";
import { entryName, isPersonEntry } from "./chatPhone.svelte";
import type { WorldInfoEntry } from "$ipc/bindings";

const entry = (p: Partial<WorldInfoEntry>): WorldInfoEntry => ({ id: "e", bookId: "b", keys: [], secondaryKeys: [], content: "", enabled: true, priority: 0, constant: false, comment: "", category: "", castName: "", ...p });

describe("로어북 항목 → 대화방 폰 연락처", () => {
	it("이름은 대사 이름 → 제목 → 첫 키워드 순", () => {
		expect(entryName(entry({ castName: "리나", comment: "리나(여동생)", keys: ["리나"] }))).toBe("리나");
		expect(entryName(entry({ comment: "카페 사장", keys: ["사장"] }))).toBe("카페 사장");
		expect(entryName(entry({ keys: [" 민준 ", "준"] }))).toBe("민준");
		expect(entryName(entry({}))).toBe("");
	});
	it("등장인물은 대사 이름이 있거나 캐릭터 분류", () => {
		expect(isPersonEntry(entry({ castName: "리나" }))).toBe(true);
		expect(isPersonEntry(entry({ category: "캐릭터" }))).toBe(true);
		expect(isPersonEntry(entry({ category: "장소", comment: "카페" }))).toBe(false);
	});
});
