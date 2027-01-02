import { describe, expect, it } from "vitest";
import { parseNaiMetadata } from "./naiMetadata";
import { sampleNaiPng, sampleNaiWebp, samplePrompt, syntheticPng, textChunk } from "./naiMetadata.fixture";

describe("NAI PNG 메타데이터", () => {
	it("알려진 필드의 실제 원문만 보존한다", async () => {
		const result = await parseNaiMetadata(sampleNaiPng());
		expect(result).toEqual({ status: "found", fields: [
			{ key: "description", text: "정확한 설명" },
			{ key: "prompt", text: samplePrompt },
			{ key: "negative", text: "avoid black" },
			{ key: "v4Prompt", text: "base style" },
			{ key: "style", text: "original style" },
			{ key: "model", text: "nai-diffusion-4-5-full" },
		] });
	});
	it("NAI가 아닌 이미지나 비어 있는 메타데이터는 추측하지 않는다", async () => {
		expect(await parseNaiMetadata(syntheticPng())).toEqual({ status: "missing" });
		expect(await parseNaiMetadata(syntheticPng(textChunk("tEXt", "Description", "not a NAI prompt")))).toEqual({ status: "missing" });
		expect(await parseNaiMetadata(new Uint8Array([1, 2, 3]))).toEqual({ status: "unsupported" });
	});
	it("잘린 PNG와 변조된 관련 텍스트 청크는 거부한다", async () => {
		const bytes = sampleNaiPng();
		expect(await parseNaiMetadata(bytes.slice(0, -3))).toEqual({ status: "invalid" });
		const changed = sampleNaiPng();
		const index = Buffer.from(changed).indexOf("NovelAI");
		changed[index] ^= 1;
		expect(await parseNaiMetadata(changed)).toEqual({ status: "invalid" });
	});
	it("표준 압축 텍스트 청크도 한도 안에서만 읽는다", async () => {
		const image = syntheticPng(textChunk("tEXt", "Software", "NovelAI"), textChunk("zTXt", "Comment", JSON.stringify({ prompt: samplePrompt })));
		expect(await parseNaiMetadata(image)).toEqual({ status: "found", fields: [{ key: "prompt", text: samplePrompt }] });
		const oversized = syntheticPng(textChunk("tEXt", "Software", "NovelAI"), textChunk("zTXt", "Comment", JSON.stringify({ prompt: "x".repeat(600 * 1024) })));
		expect(await parseNaiMetadata(oversized)).toEqual({ status: "invalid" });
	});
});
it("WebP의 표준 EXIF 설명, 소프트웨어, 댓글만 읽고 GPS를 무시한다", async () => {
	for (const prefix of [false, true]) {
		expect(await parseNaiMetadata(sampleNaiWebp(prefix))).toEqual({ status: "found", fields: [
			{ key: "description", text: "image prompt description" },
			{ key: "prompt", text: samplePrompt },
			{ key: "negative", text: "avoid black" },
			{ key: "model", text: "nai-diffusion-4-5-full" },
		] });
	}
	expect(await parseNaiMetadata(sampleNaiWebp().slice(0, -4))).toEqual({ status: "invalid" });
	const bad = sampleNaiWebp();
	new DataView(bad.buffer).setUint32(20 + 10 + 8, 0xffffffff, true);
	expect(await parseNaiMetadata(bad)).toEqual({ status: "invalid" });
});
it("JSON 설명 안의 관련 필드만 남기고 원시 JSON은 저장하지 않는다", async () => {
	const image = syntheticPng(textChunk("tEXt", "Software", "NovelAI"), textChunk("tEXt", "Description", JSON.stringify({ prompt: samplePrompt, unrelated: "private" })));
	expect(await parseNaiMetadata(image)).toEqual({ status: "found", fields: [{ key: "prompt", text: samplePrompt }] });
});