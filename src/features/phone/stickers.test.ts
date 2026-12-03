import { describe, expect, it } from "vitest";
import type { GeneratedImage } from "$ipc/bindings";
import { nextPackName, packsOf, retag, stickerKey, stickerLine, stickersOf } from "./stickers.svelte";

const g = (path: string, tags: string[], name: string | null = null, description: string | null = null) => ({ path, tags, name, description }) as unknown as GeneratedImage;

describe("이모티콘 이름 (5-K-3)", () => {
	it("팩/이름, 이름이 없으면 파일 이름에서 확장자를 뺌 (백엔드와 같은 규칙)", () => {
		expect(stickerKey("곰", "안녕.png", "x")).toBe("곰/안녕");
		expect(stickerKey("곰", null, "C:\\gen\\웃음.webp")).toBe("곰/웃음");
		expect(stickerKey(" 곰 ", "", "a/b/화남.gif")).toBe("곰/화남");
	});
	it("sticker: 태그가 붙은 그림만, 팩마다", () => {
		const list = stickersOf([g("a.png", ["sticker:곰"], "하이.png"), g("b.png", ["upload"]), g("c.png", ["sticker:곰", "sticker:고양이"])]);
		expect(list.map((s) => s.key)).toEqual(["곰/하이", "곰/c", "고양이/c"]);
	});
});

describe("팩 관리 (5-L)", () => {
	it("대표 그림은 cover 태그, 없으면 첫 그림. 팩은 이름 순", () => {
		const list = stickersOf([g("a.png", ["sticker:곰"]), g("b.png", ["sticker:곰", "sticker-cover:곰"]), g("c.png", ["sticker:고양이"])]);
		expect(packsOf(list)).toEqual([
			{ name: "고양이", cover: "c.png", count: 1 },
			{ name: "곰", cover: "b.png", count: 2 },
		]);
	});
	it("보내는 줄에 뜻을 title로", () => {
		expect(stickerLine({ key: "곰/안녕", description: '손 "흔들기"' })).toBe(`<sticker title="손 '흔들기'">곰/안녕</sticker>`);
		expect(stickerLine({ key: "곰/안녕", description: " " })).toBe("<sticker>곰/안녕</sticker>");
	});
	it("팩 이름 바꾸기·빼기는 태그만, 대표도 따라감", () => {
		expect(retag(["upload", "sticker:곰", "sticker-cover:곰"], "곰", "북극곰").sort()).toEqual(["sticker-cover:북극곰", "sticker:북극곰", "upload"].sort());
		expect(retag(["upload", "sticker:곰", "sticker:토끼"], "곰", null)).toEqual(["upload", "sticker:토끼"]);
	});
	it("새 팩 이름은 비어 있는 번호", () => {
		expect(nextPackName(["팩 1", "팩 3"], "팩")).toBe("팩 2");
		expect(nextPackName([], "Pack")).toBe("Pack 1");
	});
});
