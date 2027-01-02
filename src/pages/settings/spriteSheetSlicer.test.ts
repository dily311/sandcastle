import { afterEach, expect, it, vi } from "vitest";
import { sliceSheet } from "./spriteSheetSlicer";

afterEach(() => { vi.unstubAllGlobals(); vi.restoreAllMocks(); });

it("splits by row, skips transparent tiles and keeps a wide seated pose intact", async () => {
	const bitmap = { width: 800, height: 1600, close: vi.fn() };
	vi.stubGlobal("createImageBitmap", async () => bitmap);
	const widths: number[] = [];
	let blank = false;
	vi.spyOn(HTMLCanvasElement.prototype, "getContext").mockReturnValue({
		drawImage: (_: unknown, left: number, top: number) => { blank = left === 200 && top === 1200; },
		getImageData: () => ({ data: new Uint8ClampedArray(3200).fill(blank ? 0 : 255) }),
	} as unknown as CanvasRenderingContext2D);
	vi.spyOn(HTMLCanvasElement.prototype, "toBlob").mockImplementation(function (this: HTMLCanvasElement, finish) {
		widths.push(this.width);
		finish(new Blob(["png"]));
	});
	const rows = await sliceSheet(new File(["test"], "example.png"));
	expect(rows.map(row => row.length)).toEqual([4, 4, 4, 2]);
	expect(widths.at(-1)).toBe(400);
	expect(bitmap.close).toHaveBeenCalledOnce();
});
