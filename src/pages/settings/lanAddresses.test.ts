import { describe, expect, it } from "vitest";
import { mergeAddresses } from "./lanAddresses";

describe("mergeAddresses (P1-12)", () => {
	it("keeps saved addresses first and adds only the new ones found", () => {
		expect(mergeAddresses(["192.168.0.50", "100.64.0.2"], ["192.168.0.77", "192.168.0.50"], 16)).toEqual(["192.168.0.50", "100.64.0.2", "192.168.0.77"]);
	});

	it("dedupes IPv6 regardless of case", () => {
		expect(mergeAddresses(["FD7A::1"], ["fd7a::1", "fd7a::2"], 16)).toEqual(["FD7A::1", "fd7a::2"]);
	});

	it("makes room for found ones by letting the last saved ones go, never the first", () => {
		const saved = Array.from({ length: 4 }, (_, i) => `10.0.0.${i + 1}`);
		expect(mergeAddresses(saved, ["10.0.1.1"], 4)).toEqual(["10.0.0.1", "10.0.0.2", "10.0.0.3", "10.0.1.1"]);
	});
});
