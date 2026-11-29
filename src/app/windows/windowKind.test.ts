import { describe, expect, it } from "vitest";
import { windowKindOf } from "./windowKind";

describe("창 종류 (5-I-1)", () => {
	it("시작 스크립트가 먼저, 없으면 주소", () => {
		expect(windowKindOf({ kind: "chat", conv: "c1" }, "")).toEqual({ kind: "chat", conv: "c1" });
		expect(windowKindOf(undefined, "?w=messenger")).toEqual({ kind: "messenger" });
		expect(windowKindOf(undefined, "?w=chat&conv=c2")).toEqual({ kind: "chat", conv: "c2" });
	});
	it("대화 없는 대화방 창·모르는 값·메인 창은 null", () => {
		expect(windowKindOf(undefined, "?w=chat")).toBeNull();
		expect(windowKindOf(undefined, "?w=zzz")).toBeNull();
		expect(windowKindOf(undefined, "")).toBeNull();
	});
});
