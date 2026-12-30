import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type { AppSettingsV1_Serialize as Settings, LibraryItemV1_Serialize as Item } from "$/lib/bindings";
import type { Library } from "./library.svelte";
import { createFonts } from "./fonts";

const item = (id: string, sha: string) => ({ id, name: id, dataJson: JSON.stringify({ faces: [{ blobSha256: sha, weight: 400, italic: false }] }) }) as Item;
const settingsOf = (appFontId: string | null) => ({ appFontId, textFontId: null, monoFontId: null, textLook: { serif: false } }) as unknown as Settings;

let added: FontFace[];
let removed: FontFace[];
let loads: { face: FontFace; done: () => void; fail: () => void }[];
beforeEach(() => {
	added = [];
	removed = [];
	loads = [];
	vi.stubGlobal(
		"FontFace",
		class {
			constructor(
				public family: string,
				public source: string,
			) {}
			load() {
				return new Promise((done, fail) => loads.push({ face: this as unknown as FontFace, done: () => done(this), fail: () => fail(new Error("bad font")) }));
			}
		},
	);
	Object.defineProperty(document, "fonts", { configurable: true, value: { add: (face: FontFace) => void added.push(face), delete: (face: FontFace) => void removed.push(face) } });
});
afterEach(() => vi.unstubAllGlobals());

function setup() {
	const items = new Map([
		["a", item("a", "sha-a")],
		["b", item("b", "sha-b")],
	]);
	const library = { all: () => [...items.values()], get: (id: string | null) => (id ? items.get(id) : undefined), load: async () => {} } as unknown as Library;
	const released: string[] = [];
	const files = {
		acquire: (sha: string) => ({ url: Promise.resolve(`blob:${sha}`), release: () => void released.push(sha) }),
	};
	return { fonts: createFonts(library, files), released };
}
const settle = () => new Promise(done => setTimeout(done, 0));

describe("내 글꼴", () => {
	it("글꼴을 읽는 동안만 그림 주소를 빌리고, 실패해도 돌려준다", async () => {
		const { fonts, released } = setup();
		const applied = fonts.apply(settingsOf("a"));
		await settle();
		expect(released).toEqual([]);
		loads[0].fail();
		await applied;
		expect(released).toEqual(["sha-a"]);
		expect(added).toEqual([]);
	});

	it("늦게 끝난 예전 적용은 새 글꼴을 덮지 않고, 바뀐 글꼴은 문서에서 뺀다", async () => {
		const { fonts, released } = setup();
		const first = fonts.apply(settingsOf("a"));
		await settle();
		const second = fonts.apply(settingsOf("b"));
		await settle();
		loads[1].done();
		await second;
		expect(document.documentElement.style.getPropertyValue("--font-ui")).toContain('"b"');
		loads[0].done();
		await first;
		expect(added.map(face => face.family)).toEqual(["b"]);
		expect(document.documentElement.style.getPropertyValue("--font-ui")).toContain('"b"');
		expect(released.sort()).toEqual(["sha-a", "sha-b"]);

		const third = fonts.apply(settingsOf("a"));
		await settle();
		await third;
		expect(removed.map(face => face.family)).toEqual(["b"]);
		expect(added.map(face => face.family)).toEqual(["b", "a"]);
	});

	it("끝내면 넣은 글꼴을 모두 빼고 그 뒤에 끝난 적용은 무시한다", async () => {
		const { fonts } = setup();
		const first = fonts.apply(settingsOf("a"));
		await settle();
		loads[0].done();
		await first;
		const late = fonts.apply(settingsOf("b"));
		await settle();
		fonts.destroy();
		fonts.destroy();
		expect(removed.map(face => face.family)).toEqual(["a"]);
		loads[1].done();
		await late;
		expect(added.map(face => face.family)).toEqual(["a"]);
	});
});
