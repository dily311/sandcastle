import { afterEach, beforeEach, expect, it, vi } from "vitest";
import { commands, type ShimejiAssetInfoV1, type ShimejiSpritesV1_Serialize as Sprites } from "$/lib/bindings";
import { Playback } from "./playback";

vi.mock("$/lib/bindings", () => ({ commands: { shimejiWidgetAssetV1: vi.fn() } }));
const read = vi.mocked(commands.shimejiWidgetAssetV1);
const bitmap = vi.fn();
const asset = (sha256: string) => ({ source: "blobRef" as const, sha256 });
const info = (mimeType = "image/png", frames = 1, decodedBytes = 1024): ShimejiAssetInfoV1 =>
	({ asset: asset("a"), dataB64: "AAAA", mimeType, frames, decodedBytes });
const video = () => ({ displayWidth: 16, displayHeight: 16, duration: 100000, close: vi.fn() });
const png = () => ({ width: 16, height: 16, close: vi.fn() });
function sprites(): Sprites {
	const slot = () => ({ frames: [], fps: 12, loopMode: true, footAnchorX: 0.5, footAnchorY: 1 });
	return { still: asset("a"), walk: slot(), walkLeft: slot(), fall: slot(), customActions: [], sit: slot(), sleep: slot() };
}
function surface() {
	const ctx = { rotate: vi.fn(), translate: vi.fn(), clearRect: vi.fn(), save: vi.fn(), restore: vi.fn(), drawImage: vi.fn() };
	const canvas = document.createElement("canvas");
	canvas.width = canvas.height = 480;
	vi.spyOn(canvas, "getContext").mockReturnValue(ctx as unknown as CanvasRenderingContext2D);
	return { ctx, canvas };
}
beforeEach(() => {
	read.mockReset().mockResolvedValue(info());
	bitmap.mockReset().mockResolvedValue(png());
	vi.stubGlobal("createImageBitmap", bitmap);
	vi.stubGlobal("ImageDecoder", undefined);
});
afterEach(() => {
	vi.restoreAllMocks();
	vi.unstubAllGlobals();
});

it("anchors feet at the bottom and only bobs a single image during normal walking", async () => {
	const player = new Playback(sprites());
	const { ctx, canvas } = surface();
	await player.load();
	const bottom = () => {
		const [, , y, , height] = ctx.drawImage.mock.calls.at(-1)!;
		return y + height;
	};
	player.draw(canvas, "walk", 0, 1, false);
	expect(bottom()).toBe(480);
	const peak = 90 * Math.PI;
	player.draw(canvas, "walk", peak, 1, false);
	expect(bottom()).toBeCloseTo(480 * 0.99);
	for (const pose of ["walk", "fall", "sit", "sleep"] as const) {
		player.draw(canvas, pose, peak, 1, pose === "walk");
		expect(bottom()).toBe(480);
	}
	player.close();
});

it.each(["image/gif", "image/webp"])("plays and loops %s still art in empty slots, freezing only for reduced motion", async mime => {
	const frames = [video(), video()];
	const supported = vi.fn().mockResolvedValue(true);
	const close = vi.fn();
	vi.stubGlobal("ImageDecoder", class {
		static isTypeSupported = supported;
		async decode({ frameIndex }: { frameIndex: number }) { return { image: frames[frameIndex] }; }
		close = close;
	});
	read.mockResolvedValue(info(mime, 2, 2048));
	const player = new Playback(sprites());
	const { ctx, canvas } = surface();
	expect(await player.load()).toEqual({ usable: 1, failed: 0, degraded: false });
	expect(supported).toHaveBeenCalledWith(mime);
	expect(close).toHaveBeenCalledOnce();
	expect(player.draw(canvas, "walk", 0, 1, false)).toBe(true);
	player.draw(canvas, "walk", 100, 1, false);
	player.draw(canvas, "walk", 200, 1, false);
	player.draw(canvas, "sit", 100, 1, false);
	expect(player.draw(canvas, "sit", 100, 1, true)).toBe(false);
	expect(ctx.drawImage.mock.calls.map(([frame]) => frame)).toEqual([frames[0], frames[1], frames[0], frames[1], frames[0]]);
	expect(bitmap).not.toHaveBeenCalled();
	player.close();
	for (const frame of frames) expect(frame.close).toHaveBeenCalledOnce();
});

it.each(["unsupported", "constructor", "decode"])("falls back after %s failure and charges only the retained bitmap once", async failure => {
	const partial = video();
	const close = vi.fn(), construct = vi.fn();
	vi.stubGlobal("ImageDecoder", class {
		static async isTypeSupported() { return failure !== "unsupported"; }
		constructor() {
			construct();
			if (failure === "constructor") throw Error();
		}
		async decode({ frameIndex }: { frameIndex: number }) {
			if (frameIndex) throw Error();
			return { image: partial };
		}
		close = close;
	});
	const s = sprites();
	s.walk.frames = ["a", "b", "b"].map(id => ({ asset: asset(id), durationMs: 80 }));
	const max = 32 * 1024 * 1024;
	read.mockResolvedValueOnce(info("image/gif", 2, max)).mockResolvedValueOnce(info("image/png", 1, max - 1024));
	const first = png(), second = { width: 256, height: (max - 1024) / 1024, close: vi.fn() };
	bitmap.mockResolvedValueOnce(first).mockResolvedValueOnce(second);
	const player = new Playback(s);
	expect(await player.load()).toEqual({ usable: 2, failed: 0, degraded: true });
	expect(construct).toHaveBeenCalledTimes(failure === "unsupported" ? 0 : 1);
	expect(partial.close).toHaveBeenCalledTimes(failure === "decode" ? 1 : 0);
	expect(close).toHaveBeenCalledTimes(failure === "decode" ? 1 : 0);
	expect(read).toHaveBeenCalledTimes(2);
	expect(bitmap).toHaveBeenCalledTimes(2);
	expect(bitmap.mock.calls[0][0].type).toBe("image/gif");
	player.close();
	expect(first.close).toHaveBeenCalledOnce();
	expect(second.close).toHaveBeenCalledOnce();
});

it("copies an HTML image into a detached canvas if createImageBitmap also fails", async () => {
	bitmap.mockRejectedValue(Error());
	read.mockResolvedValue(info("image/webp", 2));
	vi.stubGlobal("Image", class { naturalWidth = 20; naturalHeight = 30; async decode() {} });
	const copy = vi.fn();
	vi.spyOn(HTMLCanvasElement.prototype, "getContext").mockReturnValue({ drawImage: copy } as unknown as CanvasRenderingContext2D);
	const player = new Playback(sprites());
	expect(await player.load()).toEqual({ usable: 1, failed: 0, degraded: true });
	expect(copy).toHaveBeenCalledOnce();
	const { ctx, canvas } = surface();
	player.draw(canvas, "sit", 0, 1, false);
	expect(ctx.drawImage.mock.calls[0][0]).toMatchObject({ width: 20, height: 30 });
	player.close();
});

it("skips unreadable and oversized assets without consuming the remaining budget", async () => {
	const s = sprites();
	s.walk.frames = ["b", "c", "a"].map(id => ({ asset: asset(id), durationMs: 80 }));
	read.mockRejectedValueOnce(Error());
	const large = { width: 4096, height: 4096, close: vi.fn() };
	bitmap.mockResolvedValueOnce(large);
	const player = new Playback(s);
	expect(await player.load()).toEqual({ usable: 1, failed: 2, degraded: true });
	expect(large.close).toHaveBeenCalledOnce();
	expect(read).toHaveBeenCalledTimes(3);
	player.close();
});

it("retries a frame after a missing context or failed draw, then caches success", async () => {
	const player = new Playback(sprites());
	await player.load();
	const { ctx, canvas } = surface();
	vi.mocked(canvas.getContext).mockReturnValueOnce(null);
	ctx.drawImage.mockImplementationOnce(() => { throw Error(); });
	for (let i = 0; i < 4; i++) player.draw(canvas, "sit", i, 1, false);
	expect(ctx.drawImage).toHaveBeenCalledTimes(2);
	expect(ctx.restore).toHaveBeenCalledTimes(2);
	player.close();
});
