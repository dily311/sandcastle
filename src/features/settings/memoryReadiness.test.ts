import { describe, expect, it } from "vitest";
import { memoryReadiness } from "./memoryReadiness";

const base = { embedApiId: "e", embedModel: "text-embedding-3-small", extractApiId: null, apiIds: ["e", "x"], autoExtract: true };

describe("memoryReadiness", () => {
	it("모두 채워지면 준비됨", () => {
		expect(memoryReadiness(base)).toEqual({ embed: true, extract: true, autoExtract: true });
	});
	it("임베딩 API나 모델이 비면 임베딩 설정 필요", () => {
		expect(memoryReadiness({ ...base, embedApiId: null }).embed).toBe(false);
		expect(memoryReadiness({ ...base, embedModel: "  " }).embed).toBe(false);
	});
	it("지워진 프로필을 가리키면 설정 필요", () => {
		expect(memoryReadiness({ ...base, embedApiId: "gone" }).embed).toBe(false);
		expect(memoryReadiness({ ...base, extractApiId: "gone" }).extract).toBe(false);
	});
	it("추출 API를 비우면 API가 하나라도 있을 때만 준비됨", () => {
		expect(memoryReadiness({ ...base, extractApiId: "" }).extract).toBe(true);
		expect(memoryReadiness({ ...base, extractApiId: null, apiIds: [] }).extract).toBe(false);
	});
	it("자동 추출 꺼짐을 그대로 알린다", () => {
		expect(memoryReadiness({ ...base, autoExtract: false }).autoExtract).toBe(false);
	});
});
