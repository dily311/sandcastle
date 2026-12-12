import { describe, expect, it } from "vitest";
import {
	lookFor,
	splitAssetKey,
	splitWho,
	type LookCharacter,
} from "./castLook";

describe("다인봇 말한 사람 그림 (5-F-2-4, M47-4)", () => {
	it("말머리에서 이름과 감정을 나눈다", () => {
		expect(splitWho("유나|smile")).toEqual({ name: "유나", emotion: "smile" });
		expect(splitWho(" 유나 ")).toEqual({ name: "유나", emotion: null });
		expect(splitWho("유나|")).toEqual({ name: "유나", emotion: null });
	});

	it("에셋 키에서 사람 이름 떼기: 긴 이름부터, 대소문자 무시, 이름 뒤가 구분자일 때만", () => {
		const names = ["Aria", "민", "민수"];
		expect(splitAssetKey("민수_smile", names)).toEqual({
			index: 2,
			emotion: "smile",
			tail: "_smile",
		});
		expect(splitAssetKey("민-cry", names)?.emotion).toBe("cry");
		expect(splitAssetKey("민 . 웃음", names)?.emotion).toBe("웃음");
		expect(splitAssetKey("민", names)).toEqual({
			index: 1,
			emotion: "",
			tail: "",
		});
		expect(splitAssetKey("ARIA_joy", names)).toEqual({
			index: 0,
			emotion: "joy",
			tail: "_joy",
		});
		expect(splitAssetKey("민호_smile", names)).toBeNull();
		expect(splitAssetKey("smile", names)).toBeNull();
	});

	const main: LookCharacter = {
		name: "Aria",
		avatar: "aria.png",
		version: "v2",
		assets: [
			{ key: "smile", path: "common.webp", enabled: true, folder: "" },
			{ key: "smile", path: "v2.webp", enabled: true, folder: "v2" },
			{ key: "Aria_angry", path: "angry.webp", enabled: true, folder: "" },
			{ key: "cry", path: "off.webp", enabled: false, folder: "" },
			{
				key: "유나_smile",
				path: "y-s.webp",
				thumbnailPath: "y-s-t.webp",
				enabled: true,
				folder: "",
			},
			{ key: "유나", path: "y.webp", enabled: true, folder: "" },
			{ key: "미나-cry", path: "m.webp", enabled: true, folder: "" },
		],
	};
	const cast = [
		{ name: "유나" },
		{ name: "미나", avatar: "mina.png" },
		{ name: "지호" },
	];
	const none = () => undefined;

	it("대화 캐릭터: 감정은 에셋 키(지금 판 → 공통, `이름_감정`도), 꺼진 것은 안 씀, 없으면 아바타", () => {
		expect(
			lookFor({ name: "Aria", emotion: "smile" }, main, cast, none)?.src,
		).toBe("v2.webp");
		expect(
			lookFor({ name: "aria", emotion: "angry" }, main, cast, none)?.src,
		).toBe("angry.webp");
		expect(
			lookFor({ name: "Aria", emotion: "cry" }, main, cast, none)?.src,
		).toBe("aria.png");
		expect(
			lookFor(
				{ name: "Aria", emotion: "smile" },
				{ ...main, version: null },
				cast,
				none,
			)?.src,
		).toBe("common.webp");
	});

	it("출연진: 대화 캐릭터의 `이름_감정` 에셋 → `이름` 기본 그림 → 프사, 없으면 null", () => {
		expect(
			lookFor({ name: "유나", emotion: "SMILE" }, main, cast, none),
		).toEqual({ src: "y-s-t.webp", full: "y-s.webp" });
		expect(
			lookFor({ name: "유나", emotion: "angry" }, main, cast, none)?.src,
		).toBe("y.webp");
		expect(
			lookFor({ name: "유나", emotion: null }, main, cast, none)?.src,
		).toBe("y.webp");
		expect(
			lookFor({ name: "미나", emotion: "cry" }, main, cast, none)?.src,
		).toBe("m.webp");
		expect(
			lookFor({ name: "미나", emotion: "joy" }, main, cast, none)?.src,
		).toBe("mina.png");
		expect(
			lookFor({ name: "지호", emotion: null }, main, cast, none),
		).toBeNull();
	});

	it("출연진이 같은 이름의 다른 앱 캐릭터보다 먼저, 출연진이 아니면 그 캐릭터", () => {
		const other: LookCharacter = { name: "유나", avatar: "other.png" };
		expect(
			lookFor({ name: "유나", emotion: null }, main, cast, () => other)?.src,
		).toBe("y.webp");
		expect(
			lookFor({ name: "유나", emotion: null }, main, [], () => other)?.src,
		).toBe("other.png");
	});

	it("별칭 (M48-4): 에셋 키가 다른 이름으로 적혀 있어도 그 출연진 것", () => {
		const m: LookCharacter = { name: "Aria", avatar: null, assets: [{ key: "Yuna_smile", path: "ys.webp", enabled: true, folder: "" }] };
		expect(lookFor({ name: "유나", emotion: "smile" }, m, [{ name: "유나", aliases: ["Yuna"] }], none)?.src).toBe("ys.webp");
		expect(lookFor({ name: "유나", emotion: "smile" }, m, [{ name: "유나" }], none)).toBeNull();
	});
});
