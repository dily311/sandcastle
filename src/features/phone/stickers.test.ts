import { describe, expect, it } from "vitest";
import type { GeneratedImage } from "$ipc/bindings";
import { stickerKey, stickersOf } from "./stickers.svelte";

describe("이모티콘 이름 (5-K-3)", () => {
	it("팩/이름, 이름이 없으면 파일 이름에서 확장자를 뺌 (백엔드와 같은 규칙)", () => {
		expect(stickerKey("곰", "안녕.png", "x")).toBe("곰/안녕");
		expect(stickerKey("곰", null, "C:\\gen\\웃음.webp")).toBe("곰/웃음");
		expect(stickerKey(" 곰 ", "", "a/b/화남.gif")).toBe("곰/화남");
	});
	it("sticker: 태그가 붙은 그림만, 팩마다", () => {
		const g = (path: string, tags: string[], name: string | null = null) => ({ path, tags, name }) as unknown as GeneratedImage;
		const list = stickersOf([g("a.png", ["sticker:곰"], "하이.png"), g("b.png", ["upload"]), g("c.png", ["sticker:곰", "sticker:고양이"])]);
		expect(list.map((s) => s.key)).toEqual(["곰/하이", "곰/c", "고양이/c"]);
	});
});
