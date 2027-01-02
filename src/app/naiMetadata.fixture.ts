import { crc32, deflateSync } from "node:zlib";

const png = Buffer.from("iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mP8/x8AAwMCAO+jQkUAAAAASUVORK5CYII=", "base64");
export function textChunk(type: string, key: string, value: string): Buffer {
	const payload = type === "zTXt"
		? Buffer.concat([Buffer.from(key + "\0\0"), deflateSync(value)])
		: type === "iTXt"
			? Buffer.concat([Buffer.from(key + "\0\0\0\0\0"), Buffer.from(value)])
			: Buffer.from(key + "\0" + value);
	const frame = Buffer.concat([Buffer.from(type), payload]);
	const len = Buffer.alloc(4);
	len.writeUInt32BE(payload.length);
	const crc = Buffer.alloc(4);
	crc.writeUInt32BE(crc32(frame));
	return Buffer.concat([len, frame, crc]);
}
export function syntheticPng(...chunks: Buffer[]): Uint8Array<ArrayBuffer> {
	return Uint8Array.from(Buffer.concat([png.subarray(0, png.length - 12), ...chunks, png.subarray(png.length - 12)]));
}
export const samplePrompt = " watercolour, <brush>, 빛 ";
export const sampleNaiPng = () => syntheticPng(
	textChunk("tEXt", "Software", "NovelAI"),
	textChunk("iTXt", "Description", "정확한 설명"),
	textChunk("tEXt", "Comment", JSON.stringify({
		prompt: samplePrompt, uc: "avoid black", style: "original style", model: "nai-diffusion-4-5-full",
		v4_prompt: { caption: { base_caption: "base style" } }, unrelated_private: "not intended to be saved"
	})),
	textChunk("tEXt", "Author", "unrelated author")
);
/** A minimal RIFF/EXIF container with standard TIFF tags, no actual user picture. */
export function sampleNaiWebp(prefix = false): Uint8Array<ArrayBuffer> {
	const software = Buffer.from("NovelAI\0");
	const description = Buffer.from("image prompt description\0");
	const comment = Buffer.concat([Buffer.from("ASCII\0\0\0"), Buffer.from(JSON.stringify({ prompt: samplePrompt, uc: "avoid black", model: "nai-diffusion-4-5-full", private: "never retain" }))]);
	const exifAt = 8 + 2 + 4 * 12 + 4;
	const dataAt = exifAt + 2 + 12 + 4;
	const tiff = Buffer.alloc(dataAt + software.length + description.length + comment.length);
	tiff.write("II");
	tiff.writeUInt16LE(42, 2);
	tiff.writeUInt32LE(8, 4);
	tiff.writeUInt16LE(4, 8);
	const entry = (at: number, tag: number, type: number, count: number, value: number) => {
		tiff.writeUInt16LE(tag, at);
		tiff.writeUInt16LE(type, at + 2);
		tiff.writeUInt32LE(count, at + 4);
		tiff.writeUInt32LE(value, at + 8);
	};
	entry(10, 305, 2, software.length, dataAt);
	entry(22, 270, 2, description.length, dataAt + software.length);
	entry(34, 34665, 4, 1, exifAt);
	// GPS pointer is unrelated and must not be followed or decoded.
	entry(46, 34853, 4, 1, 0xffffffff);
	tiff.writeUInt16LE(1, exifAt);
	entry(exifAt + 2, 37510, 7, comment.length, dataAt + software.length + description.length);
	software.copy(tiff, dataAt);
	description.copy(tiff, dataAt + software.length);
	comment.copy(tiff, dataAt + software.length + description.length);
	const exif = prefix ? Buffer.concat([Buffer.from("Exif\0\0"), tiff]) : tiff;
	const chunk = Buffer.alloc(8);
	chunk.write("EXIF");
	chunk.writeUInt32LE(exif.length, 4);
	const riff = Buffer.concat([Buffer.from("RIFF\0\0\0\0WEBP"), chunk, exif, Buffer.alloc(exif.length % 2)]);
	riff.writeUInt32LE(riff.length - 8, 4);
	return Uint8Array.from(riff);
}