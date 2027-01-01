import { isWebp, readWebpExif } from "./naiExif";
/** The source image is never stored or sent to a provider: only these exact textual fields. */
export const metadataKeys = ["description", "prompt", "negative", "v4Prompt", "v4Negative", "style", "model"] as const;
export type MetadataKey = typeof metadataKeys[number];
export type NaiMetadataField = { key: MetadataKey; text: string };
export type MetadataResult = { status: "found"; fields: NaiMetadataField[] } | { status: "missing" | "unsupported" | "invalid" };

const FILE_LIMIT = 16 * 1024 * 1024;
const TEXT_LIMIT = 512 * 1024;
const FIELD_LIMIT = 64 * 1024;
const PNG = [137, 80, 78, 71, 13, 10, 26, 10];
const utf8 = new TextDecoder("utf-8", { fatal: true });
const ascii = (bytes: Uint8Array) => Array.from(bytes, b => String.fromCharCode(b)).join("");

/** Validate saved fields as well as newly extracted ones. No other metadata is retained. */
export function metadataOf(value: unknown): NaiMetadataField[] {
	if (!Array.isArray(value)) return [];
	const seen = new Set<MetadataKey>();
	return value.flatMap((item: unknown) => {
		if (!item || typeof item !== "object") return [];
		const { key, text } = item as Partial<NaiMetadataField>;
		if (!key || !metadataKeys.includes(key) || seen.has(key) || typeof text !== "string" || !text.trim() || text.length > FIELD_LIMIT) return [];
		seen.add(key);
		return [{ key, text }];
	});
}

const crc = (bytes: Uint8Array) => {
	let value = 0xffffffff;
	for (const b of bytes) {
		value ^= b;
		for (let i = 0; i < 8; i++) value = (value >>> 1) ^ (value & 1 ? 0xedb88320 : 0);
	}
	return (value ^ 0xffffffff) >>> 0;
};
function field(bytes: Uint8Array): [Uint8Array, Uint8Array] {
	const zero = bytes.indexOf(0);
	if (zero < 0) throw new Error("invalid PNG text");
	return [bytes.subarray(0, zero), bytes.subarray(zero + 1)];
}
async function inflate(bytes: Uint8Array, limit: number): Promise<Uint8Array> {
	if (typeof DecompressionStream === "undefined") throw new Error("unsupported compression");
	// Keep the uncompressed metadata bounded, including malicious compressed chunks.
	const reader = new Response(bytes.slice().buffer).body!.pipeThrough(new DecompressionStream("deflate")).getReader();
	const chunks: Uint8Array[] = [];
	let length = 0;
	try {
		while (true) {
			const { done, value } = await reader.read();
			if (done) break;
			length += value.length;
			if (length > limit) throw new Error("metadata exceeds limit");
			chunks.push(value);
		}
	} finally {
		await reader.cancel().catch(() => {});
		reader.releaseLock();
	}
	const result = new Uint8Array(length);
	let offset = 0;
	for (const chunk of chunks) { result.set(chunk, offset); offset += chunk.length; }
	return result;
}
function decoded(bytes: Uint8Array, strict = false): string {
	try { return utf8.decode(bytes); }
	catch (error) {
		if (strict) throw error;
		// PNG tEXt is ISO-8859-1; some writers put UTF-8 in it instead.
		return ascii(bytes);
	}
}
function fieldsFrom(texts: Map<string, string>): MetadataResult {
	const description = texts.get("description");
	const objectFrom = (value: string | undefined): Record<string, unknown> | null => {
		try {
			const parsed = value ? JSON.parse(value) : null;
			return parsed && typeof parsed === "object" && !Array.isArray(parsed) ? parsed : null;
		} catch { return null; }
	};
	// Some standard text tags may contain JSON instead of a plain description. In that
	// case, extract only the known fields rather than preserving the unrelated raw JSON.
	const described = objectFrom(description);
	const meta = { ...described, ...objectFrom(texts.get("comment")) } as {
		model?: unknown; prompt?: unknown; style?: unknown; negative_prompt?: unknown; uc?: unknown;
		v4_prompt?: { caption?: { base_caption?: unknown } }; v4_negative_prompt?: { caption?: { base_caption?: unknown } };
	};
	const nai = [texts.get("software"), texts.get("source"), meta.model].some(v => typeof v === "string" && /novelai|^nai-diffusion-/i.test(v));
	if (!nai) return { status: "missing" };
	const candidates = [
		{ key: "description", text: described ? undefined : description },
		{ key: "prompt", text: meta.prompt },
		{ key: "negative", text: meta.negative_prompt ?? meta.uc },
		{ key: "v4Prompt", text: meta.v4_prompt?.caption?.base_caption },
		{ key: "v4Negative", text: meta.v4_negative_prompt?.caption?.base_caption },
		{ key: "style", text: meta.style },
		{ key: "model", text: meta.model },
	];
	const fields = metadataOf(candidates);
	return fields.length ? { status: "found", fields } : { status: "missing" };
}

/** Read standardized PNG or WebP EXIF textual chunks; no OCR, visual estimation or hidden pixel data. */
export async function parseNaiMetadata(bytes: Uint8Array): Promise<MetadataResult> {
	if (bytes.length > FILE_LIMIT) return { status: "invalid" };
	if (isWebp(bytes)) {
		try { return fieldsFrom(readWebpExif(bytes)); }
		catch { return { status: "invalid" }; }
	}
	if (!PNG.every((b, i) => bytes[i] === b)) return { status: "unsupported" };
	const data = new DataView(bytes.buffer, bytes.byteOffset, bytes.byteLength);
	const texts = new Map<string, string>();
	let offset = PNG.length;
	let total = 0;
	let ended = false;
	try {
		for (let count = 0; offset < bytes.length && count < 4096; count++) {
			if (offset + 12 > bytes.length) return { status: "invalid" };
			const length = data.getUint32(offset);
			const next = offset + 12 + length;
			if (next > bytes.length) return { status: "invalid" };
			const type = ascii(bytes.subarray(offset + 4, offset + 8));
			if (count === 0 && (type !== "IHDR" || length !== 13)) return { status: "invalid" };
			const content = bytes.subarray(offset + 8, next - 4);
			if (type === "IEND") {
				ended = length === 0 && next === bytes.length;
				break;
			}
			if (type === "tEXt" || type === "iTXt" || type === "zTXt") {
				const [keyBytes, rest] = field(content);
				const key = keyBytes.length <= 79 ? ascii(keyBytes).toLowerCase() : "";
				// Ignore unrelated tags without decoding their values.
				if (["software", "source", "description", "comment"].includes(key) && !texts.has(key)) {
					if (length > TEXT_LIMIT || crc(bytes.subarray(offset + 4, next - 4)) !== data.getUint32(next - 4)) return { status: "invalid" };
					let text = rest;
					if (type === "iTXt") {
						if (rest.length < 2 || rest[0] > 1 || rest[1] !== 0) return { status: "invalid" };
						const [, afterLanguage] = field(rest.subarray(2));
						[, text] = field(afterLanguage);
						if (rest[0] === 1) {
							if (typeof DecompressionStream === "undefined") return { status: "unsupported" };
							text = await inflate(text, TEXT_LIMIT - total);
						}
					} else if (type === "zTXt") {
						if (rest[0] !== 0) return { status: "invalid" };
						if (typeof DecompressionStream === "undefined") return { status: "unsupported" };
						text = await inflate(rest.subarray(1), TEXT_LIMIT - total);
					}
					total += text.length;
					if (total > TEXT_LIMIT) return { status: "invalid" };
					texts.set(key, decoded(text, type === "iTXt"));
				}
			}
			offset = next;
		}
		if (!ended) return { status: "invalid" };
		return fieldsFrom(texts);
	} catch {
		return { status: "invalid" };
	}
}
export async function readNaiMetadata(file: File): Promise<MetadataResult> {
	if (file.size > FILE_LIMIT) return { status: "invalid" };
	try {
		const bytes = await new Promise<ArrayBuffer>((resolve, reject) => {
			const reader = new FileReader();
			reader.onload = () => resolve(reader.result as ArrayBuffer);
			reader.onerror = () => reject(reader.error);
			reader.readAsArrayBuffer(file);
		});
		return await parseNaiMetadata(new Uint8Array(bytes));
	} catch {
		return { status: "invalid" };
	}
}