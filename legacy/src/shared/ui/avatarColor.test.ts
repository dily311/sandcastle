import { describe, expect, it } from "vitest";
import { avatarColor } from "./avatarColor";

describe("avatarColor", () => {
	it("정한 색이 먼저", () => expect(avatarColor("Aria", "#123456")).toBe("#123456"));
	it("같은 이름은 같은 색", () => expect(avatarColor("Aria")).toBe(avatarColor("Aria")));
	it("다른 이름은 다른 색", () => expect(avatarColor("Aria")).not.toBe(avatarColor("Seraphina")));
});
