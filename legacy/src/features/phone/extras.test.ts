import { describe, expect, it } from "vitest";
import type { Message } from "$ipc/bindings";
import { parseTransfer, transferLine, transferStatus } from "./extras";

describe("송금 카드 줄 (5-K-2)", () => {
	it("읽고 만들기가 서로 맞음", () => {
		expect(parseTransfer('<transfer amount="30000" memo="점심"/>')).toEqual({ amount: 30000, memo: "점심" });
		expect(parseTransfer('<transfer amount="500"/>')).toEqual({ amount: 500, memo: "" });
		expect(parseTransfer('<transfer amount="500" memo="x" status="accepted"/>')).toEqual({ amount: 500, memo: "x" });
		expect(parseTransfer("송금했어")).toBeNull();
		expect(transferLine(30000, '밥 "값"')).toBe('<transfer amount="30000" memo="밥 \'값\'"/>');
		expect(parseTransfer(transferLine(12.6, ""))).toEqual({ amount: 13, memo: "" });
	});
	it("상태는 meta, 없으면 대기", () => {
		expect(transferStatus(undefined)).toBe("pending");
		expect(transferStatus({ meta: { transfer: { status: "returned" } } } as unknown as Message)).toBe("returned");
	});
});
