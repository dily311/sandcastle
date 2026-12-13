import { describe, expect, it } from "vitest";
import { lockedPersonaToFollow } from "./personaFollow";

const exists = (id: string) => id !== "gone";

describe("lockedPersonaToFollow", () => {
	it("follows a conversation's locked persona", () => {
		expect(lockedPersonaToFollow({ personaId: "p2" }, "p1", exists)).toBe("p2");
	});
	it("does nothing when unlocked, already current, or the persona is gone", () => {
		expect(lockedPersonaToFollow({ personaId: "" }, "p1", exists)).toBeNull();
		expect(lockedPersonaToFollow({ personaId: null }, "p1", exists)).toBeNull();
		expect(lockedPersonaToFollow({ personaId: "p1" }, "p1", exists)).toBeNull();
		expect(lockedPersonaToFollow({ personaId: "gone" }, "p1", exists)).toBeNull();
		expect(lockedPersonaToFollow(undefined, "p1", exists)).toBeNull();
	});
	it("ignores character-owned phone chats but follows persona-owned ones", () => {
		const charPhone = { personaId: "p2", meta: { phone: { owner: { kind: "character", id: "c1" }, contact: { kind: "persona", id: "p2" } } } };
		expect(lockedPersonaToFollow(charPhone, "p1", exists)).toBeNull();
		const roomPhone = { personaId: "p2", meta: { phone: { owner: { kind: "persona", id: "p2" }, contact: { kind: "cast", id: "m1" } } } };
		expect(lockedPersonaToFollow(roomPhone, "p1", exists)).toBe("p2");
	});
});
