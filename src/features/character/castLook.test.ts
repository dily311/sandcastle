import { describe, expect, it } from "vitest";
import { lookFor, splitWho } from "./castLook";

describe("다인봇 말한 사람 그림 (5-F-2-4)", () => {
	it("말머리에서 이름과 감정을 나눈다", () => {
		expect(splitWho("유나|smile")).toEqual({ name: "유나", emotion: "smile" });
		expect(splitWho(" 유나 ")).toEqual({ name: "유나", emotion: null });
		expect(splitWho("유나|")).toEqual({ name: "유나", emotion: null });
	});

	const cast = [
		{ name: "유나", images: [{ emotion: "smile", path: "s.webp", thumbnailPath: "s-t.webp" }, { emotion: "", path: "base.webp" }] },
		{ name: "미나", images: [{ emotion: "cry", path: "m.webp" }] },
	];
	it("크게 볼 때는 원래 그림 (5-F-2-8)", () => {
		expect(lookFor({ name: "유나", emotion: "smile" }, () => undefined, cast)).toEqual({ src: "s-t.webp", full: "s.webp" });
	});
	it("등장인물: 감정이 맞는 그림 → 기본 그림 → 첫 그림, 없으면 null", () => {
		expect(lookFor({ name: "유나", emotion: "SMILE" }, () => undefined, cast)?.src).toBe("s-t.webp");
		expect(lookFor({ name: "유나", emotion: "angry" }, () => undefined, cast)?.src).toBe("base.webp");
		expect(lookFor({ name: "유나", emotion: null }, () => undefined, cast)?.src).toBe("base.webp");
		expect(lookFor({ name: "미나", emotion: "joy" }, () => undefined, cast)?.src).toBe("m.webp");
		expect(lookFor({ name: "없는사람", emotion: null }, () => undefined, cast)).toBeNull();
	});

	it("앱 캐릭터가 먼저: 감정은 에셋 키(지금 판 → 공통), 없으면 아바타", () => {
		const chars = [
			{
				name: "유나",
				avatar: "avatar.png",
				version: "v2",
				assets: [
					{ key: "smile", path: "common.webp", enabled: true, folder: "" },
					{ key: "smile", path: "v2.webp", enabled: true, folder: "v2" },
					{ key: "cry", path: "off.webp", enabled: false, folder: "" },
				],
			},
		];
		expect(lookFor({ name: "유나", emotion: "smile" }, (n) => chars.find((c) => c.name === n), cast)?.src).toBe("v2.webp");
		expect(lookFor({ name: "유나", emotion: "cry" }, (n) => chars.find((c) => c.name === n), cast)?.src, "꺼진 에셋은 안 씀").toBe("avatar.png");
		expect(lookFor({ name: "유나", emotion: null }, (n) => chars.find((c) => c.name === n), cast)?.src).toBe("avatar.png");
		const noAvatar = [{ name: "유나", avatar: null }];
		expect(lookFor({ name: "유나", emotion: "smile" }, (n) => noAvatar.find((c) => c.name === n), cast)?.src, "아바타가 없으면 등장인물 그림").toBe("s-t.webp");
	});
});
