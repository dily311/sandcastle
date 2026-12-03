import { describe, expect, it } from "vitest";
import { reduceTyping } from "./typing.svelte";

describe("다른 창의 입력 중 (5-I-3)", () => {
	it("채팅 생성 작업이 들어오면 그 대화가 입력 중, 끝나면 아님", () => {
		let s = reduceTyping({}, { type: "queued", data: { taskId: "t1", taskType: "chat_stream", ownerRef: "c1" } });
		expect(Object.values(s)).toEqual(["c1"]);
		s = reduceTyping(s, { type: "textDelta", data: { taskId: "t1" } });
		expect(Object.values(s)).toEqual(["c1"]);
		s = reduceTyping(s, { type: "completed", data: { taskId: "t1" } });
		expect(s).toEqual({});
	});
	it("다른 작업·대화 없는 작업은 무시, 실패·취소도 끝", () => {
		expect(reduceTyping({}, { type: "queued", data: { taskId: "t2", taskType: "translate", ownerRef: "c1" } })).toEqual({});
		expect(reduceTyping({}, { type: "queued", data: { taskId: "t3", taskType: "chat_stream", ownerRef: null } })).toEqual({});
		const s = { t4: "c2" };
		expect(reduceTyping(s, { type: "failed", data: { taskId: "t4" } })).toEqual({});
		expect(reduceTyping(s, { type: "cancelled", data: { taskId: "t4" } })).toEqual({});
	});
});
