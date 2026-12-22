import { describe, expect, it } from "vitest";
import { setLanguage, t } from "./index.svelte";

describe("조사", () => {
	it("앞말의 받침에 맞는다", () => {
		setLanguage("ko");
		const remove = (name: string) => t("people.deleteTitle", { name });
		expect(["민지", "하진", "Yuna", "Alan", "3"].map(remove)).toEqual(["민지를 삭제할까요?", "하진을 삭제할까요?", "Yuna를 삭제할까요?", "Alan을 삭제할까요?", "3을 삭제할까요?"]);
		expect(t("call.with", { name: "하진" })).toBe("하진과 통화");
		expect(t("sync.auto_fork", { title: "봄날" })).toContain("\"봄날\"이 두");
		expect(t("people.deleteTitle", { name: "★" })).toBe("★을(를) 삭제할까요?");
	});
});
