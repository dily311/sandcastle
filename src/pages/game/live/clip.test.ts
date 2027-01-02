import { describe, expect, it } from "vitest";
import { refusalOf, sizeOf, stageSetOf, withStageSet } from "./clip";

const text = (words: string) => [...words].map(c => c.charCodeAt(0));
const le = (n: number, bytes: number) => Array.from({ length: bytes }, (_, i) => (n >> (8 * i)) & 255);
const be = (n: number, bytes: number) => le(n, bytes).reverse();
const gif = (width: number, height: number, frames: number) =>
	new Uint8Array([...text("GIF89a"), ...le(width, 2), ...le(height, 2), 0x80, 0, 0, ...Array(6).fill(0), ...Array.from({ length: frames }, () => [0x21, 0xf9, 4, 0, 0, 0, 0, 0, 0x2c, ...Array(8).fill(0), 0, 2, 2, 0x4c, 1, 0]).flat(), 0x3b]);
const chunk = (kind: string, data: number[]) => [...be(data.length, 4), ...text(kind), ...data, 0, 0, 0, 0];
const png = (width: number, height: number, frames?: number) => new Uint8Array([137, ...text("PNG"), 13, 10, 26, 10, ...chunk("IHDR", [...be(width, 4), ...be(height, 4), 8, 6, 0, 0, 0]), ...(frames ? chunk("acTL", [...be(frames, 4), 0, 0, 0, 0]) : []), ...chunk("IDAT", [0])]);
const riff = (kind: string, data: number[]) => [...text(kind), ...le(data.length, 4), ...data, ...(data.length % 2 ? [0] : [])];
const webp = (width: number, height: number, frames: number) => new Uint8Array([...text("RIFF"), 0, 0, 0, 0, ...text("WEBP"), ...riff("VP8X", [2, 0, 0, 0, ...le(width - 1, 3), ...le(height - 1, 3)]), ...Array.from({ length: frames }, () => riff("ANMF", [1, 2, 3])).flat()]);

describe("무대 그림의 크기", () => {
	it("GIF, APNG, WebP의 크기와 장 수를 파일에서 읽는다", () => {
		expect(sizeOf(gif(320, 200, 12))).toEqual({ width: 320, height: 200, frames: 12 });
		expect(sizeOf(png(64, 32))).toEqual({ width: 64, height: 32, frames: 1 });
		expect(sizeOf(png(64, 32, 9))).toEqual({ width: 64, height: 32, frames: 9 });
		expect(sizeOf(webp(500, 700, 5))).toEqual({ width: 500, height: 700, frames: 5 });
		expect(sizeOf(new Uint8Array(40))).toBeNull();
	});
	it("작은 파일이라도 펼쳤을 때 상한을 넘으면 등록하지 않는다", () => {
		const refused = (bytes: Uint8Array) => refusalOf(bytes, sizeOf(bytes));
		expect(refused(gif(512, 512, 60))).toBeNull();
		expect(refused(gif(512, 512, 65))).toBe("memory");
		expect(refused(gif(100, 100, 121))).toBe("frames");
		expect(refused(png(2049, 10))).toBe("side");
		expect(refused(new Uint8Array(40))).toBe("format");
	});
	it("저장된 값이 상한을 넘거나 깨졌으면 그것만 뺀다", () => {
		const clip = { label: "idle", blobSha256: "a".repeat(64), width: 10, height: 10, frames: 1 };
		const zone = { id: "z", label: "머리", x: 0.2, y: 0, width: 0.5, height: 0.2, clip: null, lines: [] };
		const metaJson = withStageSet({ metaJson: '{"memo":1}' }, { clips: [clip, { ...clip, frames: 999 }], zones: [zone, { ...zone, x: 3 }] });
		expect(JSON.parse(metaJson).memo).toBe(1);
		expect(stageSetOf({ metaJson })).toEqual({ clips: [clip], zones: [zone] });
	});
});
