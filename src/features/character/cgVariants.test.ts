import { describe, expect, it } from "vitest";
import { baseKey, cgVariants, lookupCg, pickVariants, resolveVersionItems } from "./cgVariants";

describe("CG 같은 키 묶기 (5-E-25)", () => {
	it("끝의 -숫자만 뗀다", () => {
		expect(baseKey("smile-2")).toBe("smile");
		expect(baseKey("blue-eyes")).toBe("blue-eyes");
		expect(baseKey("-1")).toBe("-1");
	});
	it("묶음 키로 모으고, 메시지마다 고정된 하나", () => {
		const v = cgVariants(
			[
				{ key: "smile", src: "a" },
				{ key: "smile-1", src: "b" },
				{ key: "smile-2", src: "c" },
				{ key: "cry", src: "d" },
			],
			true,
		);
		expect(v.smile).toEqual(["a", "b", "c"]);
		expect(v["smile-1"]).toEqual(["b"]);
		const p1 = pickVariants(v, "m1").smile;
		expect(pickVariants(v, "m1").smile).toBe(p1);
		expect(new Set(["m1", "m2", "m3", "m4", "m5", "m6", "m7", "m8"].map((m) => pickVariants(v, m).smile)).size).toBeGreaterThan(1);
		expect(cgVariants([{ key: "smile-1", src: "b" }], false).smile).toBeUndefined();
	});
	it("선택된 에셋 버전에 없는 키워드는 기본 폴더에서 찾고, 다른 미선택 폴더는 제외한다", () => {
		const items = [
			{ key: "smile", src: "root-smile", folder: "" },
			{ key: "cry", src: "root-cry", folder: "" },
			{ key: "bg_room", src: "root-bg", folder: "" },
			{ key: "smile", src: "v2-smile", folder: "v2" },
			{ key: "special", src: "v2-special", folder: "v2" },
			{ key: "winter", src: "v1-winter", folder: "v1" },
		];
		const v2 = cgVariants(items, false, "v2");
		expect(v2.smile).toEqual(["v2-smile"]);
		expect(v2.special).toEqual(["v2-special"]);
		expect(v2.cry).toEqual(["root-cry"]);
		expect(v2.bg_room).toEqual(["root-bg"]);
		expect(v2.winter).toBeUndefined();

		const rootOnly = cgVariants(items, false, null);
		expect(rootOnly.smile).toEqual(["root-smile"]);
		expect(rootOnly.cry).toEqual(["root-cry"]);
		expect(rootOnly.special).toBeUndefined();
		expect(rootOnly.winter).toBeUndefined();

		const resolved = resolveVersionItems(items, "v2", false);
		expect(resolved.map((i) => `${i.folder}:${i.key}`)).toEqual(["v2:smile", "v2:special", ":cry", ":bg_room"]);
	});
	it("같은 키 묶기가 켜져 있어도 선택된 버전의 묶음과 기본 폴더의 묶음을 섞지 않는다", () => {
		const items = [
			{ key: "smile-1", src: "root-s1", folder: "" },
			{ key: "smile-2", src: "root-s2", folder: "" },
			{ key: "cry-1", src: "root-c1", folder: "" },
			{ key: "smile-1", src: "v2-s1", folder: "v2" },
		];
		const v2 = cgVariants(items, true, "v2");
		expect(v2.smile).toEqual(["v2-s1"]);
		expect(v2["smile-1"]).toEqual(["v2-s1"]);
		expect(v2["smile-2"]).toEqual(["root-s2"]);
		expect(v2.cry).toEqual(["root-c1"]);
	});
	it("대소문자·따옴표·확장자 차이가 있어도 에셋을 찾는다", () => {
		const v = cgVariants([{ key: "Smile", src: "src-smile", folder: "" }], false, null);
		const picked = pickVariants(v, "m1");
		expect(lookupCg(picked, "Smile")).toBe("src-smile");
		expect(lookupCg(picked, " smile ")).toBe("src-smile");
		expect(lookupCg(picked, '"SMILE"')).toBe("src-smile");
		expect(lookupCg(picked, "smile.png")).toBe("src-smile");
	});
});
