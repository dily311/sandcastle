import { expect, it } from "vitest";
import { dollars, microOf } from "./money";

it("작은 금액도 0으로 보이지 않는다", () => {
	expect(dollars("0", "ko")).toBe("$0.00");
	expect(dollars("13", "ko")).toBe("$0.000013");
	expect(dollars("4120", "ko")).toBe("$0.0041");
	expect(dollars("5000000", "ko")).toBe("$5.00");
});
it("적은 금액만 받는다", () => {
	expect(microOf("$1.5")).toBe(1_500_000);
	expect(microOf("0,1")).toBe(100_000);
	expect(microOf("-1")).toBeUndefined();
	expect(microOf("많이")).toBeUndefined();
});
