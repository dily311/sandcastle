import { commands, type ShimejiAssetRefV1 as Asset, type ShimejiSpritesV1_Serialize as Sprites } from "$/lib/bindings";
import { choose, frameAt, keyOf, poses, type Pose } from "./shimejiMachine";

interface Frame {
	image: VideoFrame | ImageBitmap;
	duration: number;
}

export class Playback {
	private images = new Map<string, Frame[]>();
	private stopped = false;
	private decoded = 0;
	private last?: Frame;
	private facing = 0;
	private pose?: Pose;

	constructor(private sprites: Sprites) {}

	async load() {
		const { still } = this.sprites;
		const refs = [...(still ? [still] : []), ...poses.flatMap(p => this.sprites[p].frames.map(f => f.asset))];
		for (const asset of refs) {
			if (this.stopped) return;
			if (this.images.has(keyOf(asset))) continue;
			const frames = await this.decode(asset);
			if (this.stopped) frames.forEach(f => f.image.close());
			else if (frames.length) this.images.set(keyOf(asset), frames);
		}
	}

	private async decode(asset: Asset): Promise<Frame[]> {
		const frames: Frame[] = [];
		let decoder: ImageDecoder | undefined;
		try {
			const info = await commands.shimejiWidgetAssetV1(asset);
			// A missing file may have reappeared since the configuration was checked.
			if (this.decoded + info.decodedBytes > 32 * 1024 * 1024) return [];
			this.decoded += info.decodedBytes;
			const data = Uint8Array.from(atob(info.dataB64), ch => ch.charCodeAt(0));
			if (info.frames === 1 || typeof ImageDecoder === "undefined") {
				return [{ image: await createImageBitmap(new Blob([data], { type: info.mimeType })), duration: 0 }];
			}
			decoder = new ImageDecoder({ data, type: info.mimeType });
			for (let frameIndex = 0; frameIndex < info.frames && !this.stopped; frameIndex++) {
				const { image } = await decoder.decode({ frameIndex });
				frames.push({ image, duration: Math.max(1000 / 24, (image.duration || 83000) / 1000) });
			}
			return frames;
		} catch {
			frames.forEach(f => f.image.close());
			return [];
		} finally {
			decoder?.close();
		}
	}

	draw(canvas: HTMLCanvasElement, pose: Pose, elapsed: number, facing: number, reduced: boolean) {
		const slot = choose(this.sprites, pose, reduced, a => this.images.has(keyOf(a)));
		if (!slot) {
			canvas.getContext("2d")?.clearRect(0, 0, canvas.width, canvas.height);
			return false;
		}
		const frames = slot.frames.flatMap(f => this.images.get(keyOf(f.asset)) ?? []);
		const durations = frames.map((f, i) => f.duration || slot.frames[i]?.durationMs || 1000 / slot.fps);
		const frame = frames["frozen" in slot ? 0 : frameAt(elapsed, durations, slot.loopMode)];
		if (this.last !== frame || facing !== this.facing || pose !== this.pose) {
			this.last = frame;
			this.facing = facing;
			this.pose = pose;
			const ctx = canvas.getContext("2d")!;
			const img = frame.image;
			const w = "width" in img ? img.width : img.displayWidth;
			const h = "height" in img ? img.height : img.displayHeight;
			const size = canvas.width;
			const ratio = size * 0.84 / Math.max(w, h);
			const width = w * ratio, height = h * ratio;
			const x = Math.max(0, Math.min(size - width, size / 2 - width * (slot.footAnchorX ?? 0.5)));
			const y = Math.max(0, Math.min(size - height, size * 0.94 - height * (slot.footAnchorY ?? 1)));
			ctx.clearRect(0, 0, size, size);
			ctx.save();
			if (facing < 0) { ctx.translate(size, 0); ctx.scale(-1, 1); }
			ctx.drawImage(img, x, y, width, height);
			ctx.restore();
		}
		return frames.length > 1 && !("frozen" in slot);
	}

	close() {
		this.stopped = true;
		for (const frames of this.images.values()) frames.forEach(f => f.image.close());
		this.images.clear();
		this.last = undefined;
	}
}
