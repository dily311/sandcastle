/** Standard WebP RIFF/EXIF text tags only. Never follows GPS, thumbnails or other private IFDs. */
const LIMIT = 512 * 1024;
const ascii = (data: Uint8Array) => Array.from(data, b => String.fromCharCode(b)).join("");
const text = (data: Uint8Array) => {
	try { return new TextDecoder("utf-8", { fatal: true }).decode(data); }
	catch { return ascii(data); }
};
const clean = (text: string) => text.replace(/\0+$/, "");
export const isWebp = (bytes: Uint8Array) => bytes.length >= 12 && ascii(bytes.subarray(0, 4)) === "RIFF" && ascii(bytes.subarray(8, 12)) === "WEBP";
function exifText(exif: Uint8Array): Map<string, string> {
	if (ascii(exif.subarray(0, 6)) === "Exif\0\0") exif = exif.subarray(6);
	const view = new DataView(exif.buffer, exif.byteOffset, exif.byteLength);
	const little = ascii(exif.subarray(0, 2)) === "II";
	if ((!little && ascii(exif.subarray(0, 2)) !== "MM") || exif.length < 8 || view.getUint16(2, little) !== 42) throw new Error("invalid EXIF TIFF");
	const u16 = (at: number) => view.getUint16(at, little);
	const u32 = (at: number) => view.getUint32(at, little);
	const tags = new Map<string, string>();
	let exifOffset: number | null = null;
	const payload = (at: number): Uint8Array => {
		// These particular types contain exactly one byte per declared unit.
		const length = u32(at + 4);
		const start = length <= 4 ? at + 8 : u32(at + 8);
		if (length > LIMIT || start + length > exif.length) throw new Error("invalid EXIF text");
		return exif.subarray(start, start + length);
	};
	const readIfd = (offset: number, separate: boolean) => {
		if (offset < 8 || offset + 2 > exif.length) throw new Error("invalid TIFF IFD");
		const count = u16(offset);
		if (count > 1024 || offset + 2 + count * 12 + 4 > exif.length) throw new Error("invalid TIFF directory");
		for (let i = 0; i < count; i++) {
			const at = offset + 2 + i * 12;
			const tag = u16(at);
			const type = u16(at + 2);
			if (!separate && tag === 34665 && type === 4 && u32(at + 4) === 1) exifOffset = u32(at + 8);
			else if (!separate && tag === 270 && type === 2) tags.set("description", clean(text(payload(at))));
			else if (!separate && tag === 305 && type === 2) tags.set("software", clean(text(payload(at))));
			else if (tag === 37510 && type === 7) {
				const data = payload(at);
				const encoding = ascii(data.subarray(0, 8));
				if (encoding === "ASCII\0\0\0") tags.set("comment", clean(text(data.subarray(8))));
				else if (encoding === "UNICODE\0") {
					const b = data.subarray(8);
					if (b.length % 2 !== 0) throw new Error("invalid Unicode EXIF");
					const bom = b[0] === 0xff && b[1] === 0xfe ? "utf-16le" : b[0] === 0xfe && b[1] === 0xff ? "utf-16be" : little ? "utf-16le" : "utf-16be";
					tags.set("comment", clean(new TextDecoder(bom, { fatal: true }).decode(b)));
				}
				// Other character encodings and custom payloads are intentionally not interpreted.
			}
		}
	};
	readIfd(u32(4), false);
	if (exifOffset !== null) readIfd(exifOffset, true);
	return tags;
}
/** Validate RIFF bounds and read exactly its first standard EXIF chunk. */
export function readWebpExif(bytes: Uint8Array): Map<string, string> {
	const view = new DataView(bytes.buffer, bytes.byteOffset, bytes.byteLength);
	if (!isWebp(bytes) || view.getUint32(4, true) + 8 !== bytes.length) throw new Error("invalid WebP RIFF");
	let result: Map<string, string> | null = null;
	let offset = 12;
	for (let count = 0; offset < bytes.length && count < 4096; count++) {
		if (offset + 8 > bytes.length) throw new Error("truncated RIFF");
		const type = ascii(bytes.subarray(offset, offset + 4));
		const length = view.getUint32(offset + 4, true);
		const end = offset + 8 + length;
		const next = end + (length % 2);
		if (next > bytes.length) throw new Error("truncated RIFF chunk");
		if (type === "EXIF" && result === null) {
			if (length > LIMIT) throw new Error("EXIF exceeds limit");
			result = exifText(bytes.subarray(offset + 8, end));
		}
		offset = next;
	}
	if (offset !== bytes.length) throw new Error("too many RIFF chunks");
	return result ?? new Map();
}