import { commands, type ShimejiAssetInfoV1 as Info, type ShimejiSpritesV1_Serialize as Sprites } from "$/lib/bindings";
import { choose, frameAt, keyOf, poses, type VisualPose } from "./shimejiMachine";

interface Frame {
	image: VideoFrame | ImageBitmap | HTMLCanvasElement;
	duration: number;
}

export interface LoadResult {
	usable: number;
	failed: number;
	degraded: boolean;
}

const budget = 32 * 1024 * 1024;

function release({ image }: Frame) {
	if ("close" in image) image.close();
	else image.width = image.height = 0;
}

async function staticFrame(info: Info, data: Uint8Array<ArrayBuffer>) {
	try {
		return await createImageBitmap(new Blob([data], { type: info.mimeType }));
	} catch {
		// Copy a single frame so an animated <img> cannot keep playing in reduced motion.
		const image = new Image();
		image.src = "data:" + info.mimeType + ";base64," + info.dataB64;
		await image.decode();
		const copy = document.createElement("canvas");
		copy.width = image.naturalWidth;
		copy.height = image.naturalHeight;
		const ctx = copy.getContext("2d");
		if (!ctx) return null;
		ctx.drawImage(image, 0, 0);
		return copy;
	}
}

export class Playback {
	private images = new Map<string, Frame[]>();
	private stopped = false;
	private decoded = 0;
	private last?: Frame;
	private facing = 0;
	private pose?: VisualPose;
	private bob = 0;

	constructor(private sprites: Sprites) {}

	async load(): Promise<LoadResult> {
		const { still } = this.sprites;
		const slots = [...poses.map(p => this.sprites[p]), this.sprites.walkLeft, this.sprites.fall, ...this.sprites.customActions.map(a => a.slot)];
		const refs = [...(still ? [still] : []), ...slots.flatMap(slot => slot.frames.map(f => f.asset))];
		const unique = new Map(refs.map(asset => [keyOf(asset), asset]));
		let degraded = false;
		for (const [key, asset] of unique) {
			if (this.stopped) break;
			if (this.images.has(key)) continue;
			try {
				const info = await commands.shimejiWidgetAssetV1(asset);
				if (this.stopped) break;
				const decoded = await this.decode(info);
				if (!decoded) continue;
				const { frames, bytes } = decoded;
				if (this.stopped || this.decoded + bytes > budget) {
					frames.forEach(release);
					continue;
				}
				this.images.set(key, frames);
				this.decoded += bytes;
				if (frames.length < info.frames) degraded = true;
			} catch { /* Missing or unreadable assets do not invalidate the other frames. */ }
		}
		const usable = this.images.size;
		const failed = unique.size - usable;
		return { usable, failed, degraded: degraded || failed > 0 };
	}

	private async decode(info: Info) {
		const data = Uint8Array.from(atob(info.dataB64), ch => ch.charCodeAt(0));
		if (info.frames > 1 && typeof ImageDecoder !== "undefined" && this.decoded + info.decodedBytes <= budget) {
			const frames: Frame[] = [];
			let decoder: ImageDecoder | undefined;
			try {
				if (await ImageDecoder.isTypeSupported?.(info.mimeType) !== false && !this.stopped) {
					decoder = new ImageDecoder({ data, type: info.mimeType });
					for (let frameIndex = 0; frameIndex < info.frames && !this.stopped; frameIndex++) {
						const { image } = await decoder.decode({ frameIndex });
						frames.push({ image, duration: Math.max(1000 / 24, (image.duration || 83000) / 1000) });
					}
					return { frames, bytes: info.decodedBytes };
				}
			} catch {
				frames.forEach(release);
			} finally {
				decoder?.close();
			}
		}
		if (this.stopped) return null;
		const image = await staticFrame(info, data);
		if (!image) return null;
		return { frames: [{ image, duration: 0 }], bytes: image.width * image.height * 4 };
	}

	draw(canvas: HTMLCanvasElement, pose: VisualPose, elapsed: number, facing: number, reduced: boolean) {
		if (pose === "walk" && facing < 0 && !reduced && this.sprites.walkLeft.frames.some(f => this.images.has(keyOf(f.asset)))) {
			pose = "walkLeft";
			facing = 1;
		}
		const slot = choose(this.sprites, pose, reduced, a => this.images.has(keyOf(a)));
		if (!slot) return false;
		const frames = slot.frames.flatMap(f => this.images.get(keyOf(f.asset)) ?? []);
		const durations = frames.map((f, i) => f.duration || slot.frames[i]?.durationMs || 1000 / slot.fps);
		const active = !slot.frozen && frames.length > 1;
		const frame = frames[active ? frameAt(elapsed, durations, slot.loopMode) : 0];
		const size = canvas.width;
		const stride = (pose === "walk" || pose === "walkLeft") && !reduced && frames.length === 1;
		const bob = stride ? (1 - Math.cos(elapsed / 90)) * size * 0.005 : 0;
		if (this.last === frame && facing === this.facing && pose === this.pose && bob === this.bob) return active;

		const ctx = canvas.getContext("2d");
		if (!ctx) return active;
		const img = frame.image;
		const w = "width" in img ? img.width : img.displayWidth;
		const h = "height" in img ? img.height : img.displayHeight;
		const ratio = size * 0.84 / Math.max(w, h);
		const width = w * ratio, height = h * ratio;
		const x = Math.max(0, Math.min(size - width, size / 2 - width * (slot.footAnchorX ?? 0.5)));
		const y = Math.max(0, size - height * (slot.footAnchorY ?? 1) - bob);
		ctx.save();
		try {
			ctx.clearRect(0, 0, size, size);
			if (facing < 0) { ctx.translate(size, 0); ctx.scale(-1, 1); }
			if (stride) {
				ctx.translate(size / 2, size);
				ctx.rotate(Math.sin(elapsed / 180) * 0.024);
				ctx.translate(-size / 2, -size);
			}
			ctx.drawImage(img, x, y, width, height);
			this.last = frame;
			this.facing = facing;
			this.pose = pose;
			this.bob = bob;
		} catch {
			this.last = undefined;
		} finally {
			ctx.restore();
		}
		return active;
	}

	close() {
		this.stopped = true;
		for (const frames of this.images.values()) frames.forEach(release);
		this.images.clear();
		this.last = undefined;
	}
}
