import { describe, expect, it } from "vitest";
import { mergeLanAddresses } from "./lanAddresses";

describe("mergeLanAddresses (P1-12)", () => {
	it("keeps saved addresses first and adds only the new ones found", () => {
		expect(mergeLanAddresses(["192.168.0.50", "100.64.0.2"], ["192.168.0.77", "192.168.0.50"])).toEqual(["192.168.0.50", "100.64.0.2", "192.168.0.77"]);
	});

	it("dedupes IPv6 regardless of case", () => {
		expect(mergeLanAddresses(["FD7A::1"], ["fd7a::1", "fd7a::2"])).toEqual(["FD7A::1", "fd7a::2"]);
	});

	it("never drops a saved address, even when 16 new ones arrive", () => {
		const saved = ["192.168.0.50", "100.64.0.2", "192.168.0.50"];
		const found = Array.from({ length: 16 }, (_, i) => `10.0.1.${i + 1}`);
		const merged = mergeLanAddresses(saved, found);
		expect(merged).toHaveLength(16);
		expect(merged.slice(0, 2)).toEqual(["192.168.0.50", "100.64.0.2"]);
		expect(merged.slice(2)).toEqual(found.slice(0, 14));
	});

	it("adds nothing when the saved ones already fill the list", () => {
		const saved = Array.from({ length: 4 }, (_, i) => `10.0.0.${i + 1}`);
		expect(mergeLanAddresses(saved, ["10.0.1.1"], 4)).toEqual(saved);
	});
});
