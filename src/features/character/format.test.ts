import { describe, expect, it } from "vitest";
import { fillNames } from "./format";

describe("fillNames", () => {
	it("{{char}}/{{user}}를 이름으로 바꾼다", () => {
		expect(fillNames("{{char}}와 {{ User }}", { char: "엘리안", user: "나" })).toBe("엘리안와 나");
		expect(fillNames("{{user}}", {})).toBe("{{user}}");
	});
});
