import { parse } from "$/app/people";

export interface Clip {
	label: string;
	blobSha256: string;
	width: number;
	height: number;
	frames: number;
}
/** A part of the picture that answers a touch by itself. Places are shares of the picture. */
export interface HitZone {
	id: string;
	label: string;
	x: number;
	y: number;
	width: number;
	height: number;
	clip: string | null;
	lines: string[];
}
export interface StageSet {
	clips: Clip[];
	zones: HitZone[];
}
export interface Size {
	width: number;
	height: number;
	frames: number;
}
export const LIMITS = { side: 2048, frames: 120, memory: 64 * 1024 * 1024, file: 16 * 1024 * 1024 };

const ascii = (bytes: Uint8Array, at: number, length: number) => String.fromCharCode(...bytes.subarray(at, at + length));

function gif(bytes: Uint8Array, view: DataView): Size {
	const table = (packed: number) => (packed & 0x80 ? 3 << ((packed & 7) + 1) : 0);
	let at = 13 + table(bytes[10]);
	let frames = 0;
	const skip = () => {
		while (bytes[at]) at += bytes[at] + 1;
		at++;
	};
	while (at < bytes.length && bytes[at] !== 0x3b) {
		if (bytes[at] === 0x2c) {
			frames++;
			at += 10 + table(bytes[at + 9]) + 1;
		} else if (bytes[at] === 0x21) at += 2;
		else break;
		skip();
	}
	return { width: view.getUint16(6, true), height: view.getUint16(8, true), frames };
}
function png(bytes: Uint8Array, view: DataView): Size {
	let frames = 1;
	for (let at = 8; at + 12 <= bytes.length; at += 12 + view.getUint32(at)) {
		const kind = ascii(bytes, at + 4, 4);
		if (kind === "acTL") frames = view.getUint32(at + 8);
		if (kind === "IDAT") break;
	}
	return { width: view.getUint32(16), height: view.getUint32(20), frames };
}
function webp(bytes: Uint8Array, view: DataView): Size | null {
	const three = (at: number) => 1 + bytes[at] + (bytes[at + 1] << 8) + (bytes[at + 2] << 16);
	const kind = ascii(bytes, 12, 4);
	if (kind === "VP8 ") return { width: view.getUint16(26, true) & 0x3fff, height: view.getUint16(28, true) & 0x3fff, frames: 1 };
	if (kind === "VP8L") {
		const bits = view.getUint32(21, true);
		return { width: 1 + (bits & 0x3fff), height: 1 + ((bits >> 14) & 0x3fff), frames: 1 };
	}
	if (kind !== "VP8X") return null;
	let frames = 0;
	for (let at = 12; at + 8 <= bytes.length; ) {
		if (ascii(bytes, at, 4) === "ANMF") frames++;
		const size = view.getUint32(at + 4, true);
		at += 8 + size + (size % 2);
	}
	return { width: three(24), height: three(27), frames: Math.max(1, frames) };
}
/** Reads how large a picture becomes when it is shown. The file itself says little about that. */
export function sizeOf(bytes: Uint8Array): Size | null {
	if (bytes.length < 30) return null;
	const view = new DataView(bytes.buffer, bytes.byteOffset, bytes.byteLength);
	try {
		if (ascii(bytes, 0, 4) === "GIF8") return gif(bytes, view);
		if (ascii(bytes, 1, 3) === "PNG") return png(bytes, view);
		if (ascii(bytes, 0, 4) === "RIFF" && ascii(bytes, 8, 4) === "WEBP") return webp(bytes, view);
	} catch {
		// Cut short, so it is not a picture anyone can show.
	}
	return null;
}
export type Refusal = "format" | "side" | "frames" | "memory" | "file";
export function refusalOf(bytes: Uint8Array, size: Size | null): Refusal | null {
	if (bytes.length > LIMITS.file) return "file";
	if (!size || !size.width || !size.height || !size.frames) return "format";
	if (size.width > LIMITS.side || size.height > LIMITS.side) return "side";
	if (size.frames > LIMITS.frames) return "frames";
	return size.width * size.height * 4 * size.frames > LIMITS.memory ? "memory" : null;
}

const share = (value: unknown) => typeof value === "number" && value >= 0 && value <= 1;
/** What a person brings to the stage, kept with them so that every story shows the same. */
export function stageSetOf(person: { metaJson: string } | undefined): StageSet {
	const stage = parse(person?.metaJson ?? "{}").gameStage as { version?: unknown; mediaClips?: unknown; hitZones?: unknown } | undefined;
	if (stage?.version !== 1) return { clips: [], zones: [] };
	const list = <T>(value: unknown, fits: (one: T) => boolean): T[] => (Array.isArray(value) ? value.filter(one => one && typeof one === "object" && fits(one)) : []);
	const within = ({ width, height, frames }: Size) => width <= LIMITS.side && height <= LIMITS.side && frames <= LIMITS.frames && width * height * 4 * frames <= LIMITS.memory;
	return {
		clips: list<Clip>(stage.mediaClips, c => typeof c.label === "string" && /^[0-9a-f]{64}$/.test(c.blobSha256) && within(c)),
		zones: list<HitZone>(stage.hitZones, z => typeof z.id === "string" && typeof z.label === "string" && [z.x, z.y, z.width, z.height].every(share) && Array.isArray(z.lines)),
	};
}
export const withStageSet = (person: { metaJson: string }, { clips, zones }: StageSet) => JSON.stringify({ ...parse(person.metaJson), gameStage: { version: 1, mediaClips: clips, hitZones: zones } });
