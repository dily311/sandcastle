import type { commands } from "$/lib/bindings";

type MediaCommands = Pick<typeof commands, "translateV1" | "speechV1" | "imageGenerateV1" | "imagePromptV1" | "chapterSummarizeV1" | "asideGenerateV1" | "routineGenerateV1">;

export function createMediaMockHandlers(requireStoryReady: () => void): MediaCommands {
	return {
		translateV1: async input => {
			requireStoryReady();
			return input.texts.map(text => (text.trim() ? `[${input.language ?? "Korean"}] ${text}` : text));
		},
		speechV1: async () => {
			requireStoryReady();
			return { mimeType: "audio/wav", dataBase64: "UklGRiQAAABXQVZFZm10IBAAAAABAAEAwF0AAIC7AAACABAAZGF0YQAAAAA=" };
		},
		imageGenerateV1: async input => {
			requireStoryReady();
			return { blobSha256: "a".repeat(64), mimeType: "image/png", byteLen: 0, seed: input.seed ?? 1, eventSeq: input.afterSeq ? "999" : null };
		},
		chapterSummarizeV1: async () => "둘은 서점에서 만나기로 했다.",
		asideGenerateV1: async input => `부탁한 글: ${input.request}`,
		routineGenerateV1: async () => 2,
		imagePromptV1: async () => "a lighthouse in fog, soft light",
	};
}
