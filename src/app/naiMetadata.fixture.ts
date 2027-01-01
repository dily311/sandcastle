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