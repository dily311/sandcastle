import { describe, expect, it } from "vitest";
import type { SnsPost } from "$ipc/bindings";
import { formatCompactCount, readXMeta, tokenizeXText } from "./xFormat";
import { anonCode, readThreadicMeta, tokenizeResText } from "./threadicFormat";

function stubPost(overrides: Partial<SnsPost> = {}): SnsPost {
	return {
		id: "p1",
		app: "x",
		ownerKind: "persona",
		ownerId: "min",
		authorKind: "character",
		authorId: "sera",
		authorName: "Seraphina",
		handle: "sera_forest",
		caption: "Hello #eldoria @aria_knight!",
		imagePrompt: "",
		imagePath: null,
		location: "",
		likes: 42,
		liked: false,
		meta: null,
		createdAt: 1_800_000_000_000,
		updatedAt: 1_800_000_000_000,
		comments: [],
		...overrides,
	};
}

describe("xFormat", () => {
	it("formats compact counts like X", () => {
		expect(formatCompactCount(0)).toBe("");
		expect(formatCompactCount(42)).toBe("42");
		expect(formatCompactCount(1250)).toBe("1.3K");
		expect(formatCompactCount(12000)).toBe("12K");
		expect(formatCompactCount(2_400_000)).toBe("2.4M");
	});

	it("tokenizes hashtags and mentions safely", () => {
		expect(tokenizeXText("오늘 #엘도리아 숲에서 @sera_forest 만남")).toEqual([
			{ kind: "text", value: "오늘 " },
			{ kind: "tag", value: "#엘도리아" },
			{ kind: "text", value: " 숲에서 " },
			{ kind: "mention", value: "@sera_forest" },
			{ kind: "text", value: " 만남" },
		]);
	});

	it("reads X metadata with fallbacks and quoted post", () => {
		const meta = readXMeta(
			stubPost({
				meta: {
					reposts: 9,
					reposted: true,
					views: 1500,
					bookmarked: true,
					verified: true,
					quoted: { author: "Aria", handle: "@aria", text: "hi" },
				},
			}),
		);
		expect(meta).toEqual({
			reposts: 9,
			reposted: true,
			views: 1500,
			bookmarked: true,
			verified: true,
			quoted: { author: "Aria", handle: "aria", text: "hi" },
		});
	});
});

describe("threadicFormat", () => {
	it("reads board and title with fallback to first line of caption", () => {
		const meta = readThreadicMeta(stubPost({ app: "threadic", caption: "첫 줄 제목\n둘째 줄", meta: null }), "잡담");
		expect(meta).toEqual({ title: "첫 줄 제목", board: "잡담", anonymous: true });

		const explicit = readThreadicMeta(stubPost({ app: "threadic", meta: { board: "괴담", title: "숲 소리", anonymous: false } }), "잡담");
		expect(explicit).toEqual({ title: "숲 소리", board: "괴담", anonymous: false });
	});

	it("generates deterministic per-thread anonymous IDs", () => {
		const a1 = anonCode("thread-1", "op:sera");
		const a2 = anonCode("thread-1", "op:sera");
		const b = anonCode("thread-2", "op:sera");
		expect(a1).toHaveLength(6);
		expect(a1).toBe(a2);
		expect(a1).not.toBe(b);
	});

	it("tokenizes >>N anchors in res text", () => {
		expect(tokenizeResText(">>1 >>12 진짜임??")).toEqual([
			{ kind: "anchor", value: ">>1", target: 1 },
			{ kind: "text", value: " " },
			{ kind: "anchor", value: ">>12", target: 12 },
			{ kind: "text", value: " 진짜임??" },
		]);
	});
});
