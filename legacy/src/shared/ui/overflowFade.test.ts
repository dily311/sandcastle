import { describe, expect, it } from "vitest";
import { moreSides } from "./overflowFade";

describe("moreSides", () => {
	it("넘치지 않으면 없음", () => expect(moreSides(0, 300, 300)).toBeNull());
	it("처음엔 오른쪽", () => expect(moreSides(0, 400, 300)).toBe("right"));
	it("가운데면 양쪽", () => expect(moreSides(50, 400, 300)).toBe("both"));
	it("끝이면 왼쪽", () => expect(moreSides(100, 400, 300)).toBe("left"));
});
