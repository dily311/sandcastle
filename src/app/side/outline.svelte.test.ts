import { flushSync } from "svelte";
import { describe, expect, it, vi } from "vitest";
import type { OutlineV1 as Outline, StoryRecordV1_Serialize as Story } from "$/lib/bindings";
import type { AppState } from "../state.svelte";
import { createOutline } from "./outline.svelte";

function makeStory(id: string, updatedAtMs = "1000"): Story {
	return {
		id,
		title: `Story ${id}`,
		parentId: null,
		forkSeq: null,
		forkRevision: null,
		personaId: "person-me",
		clock: {
			storyId: id,
			driver: "manual",
			storedClockAtMs: "0",
			anchorRealAtMs: null,
			paused: false,
			storyCapHours: null,
			effectiveClockAtMs: "0",
			capExceeded: false,
		},
		cacheEpoch: "1",
		metaJson: "{}",
		deletedAtMs: null,
		purged: false,
		createdAtMs: "0",
		updatedAtMs,
	};
}

function makeOutlineResponse(storyId: string, entries: Array<{ seq: string; number: number; words: string }>, next: string | null = null): Outline {
	return {
		chapters: [{ seq: "0", title: "", first: 1, entries: Math.max(entries.length, 1), matched: entries.length }],
		entries: entries.map(e => ({ ...e, channel: "scene" })),
		next,
		total: entries.length,
		matched: entries.length,
	};
}

const settle = () => new Promise(done => setTimeout(done, 10));

describe("createOutline 세대 가드와 페이지 복원", () => {
	it("more() 응답이 스토리 전환 뒤 늦게 도착하면 폐기한다", async () => {
		let resolveMore!: (res: Outline) => void;
		const storyOutlineV1 = vi.fn(async (input: { storyId: string; chapterSeq: string | null; afterSeq?: string | null; limit: number }) => {
			if (input.afterSeq === "1") {
				return new Promise<Outline>(resolve => {
					resolveMore = resolve;
				});
			}
			if (input.storyId === "story-a") {
				return makeOutlineResponse("story-a", [{ seq: "1", number: 1, words: "A 첫 줄" }], "1");
			}
			return makeOutlineResponse("story-b", [{ seq: "10", number: 1, words: "B 첫 줄" }], null);
		});

		let currentStory = $state(makeStory("story-a"));
		const app = {
			personaEpoch: 0,
			changes: 0,
			commands: { storyOutlineV1 },
		} as unknown as AppState;

		let outline!: ReturnType<typeof createOutline>;
		const stop = $effect.root(() => {
			outline = createOutline(app, () => currentStory, () => ["0"]);
		});

		try {
			flushSync();
			await settle();
			await settle();
			expect(outline.entriesOf("0").entries.map(e => e.seq)).toEqual(["1"]);

			// Kick off pagination on story-a
			const pendingMore = outline.more("0");
			await settle();

			// Switch to story-b before story-a's more() resolves
			currentStory = makeStory("story-b", "2000");
			flushSync();
			await settle();
			await settle();
			expect(outline.entriesOf("0").entries.map(e => e.seq)).toEqual(["10"]);

			// Now story-a's stale more() resolves -> must NOT overwrite story-b
			resolveMore(makeOutlineResponse("story-a", [{ seq: "2", number: 2, words: "A 둘째 줄" }], null));
			await pendingMore;
			await settle();
			expect(outline.entriesOf("0").entries.map(e => e.seq)).toEqual(["10"]);
		} finally {
			stop();
		}
	});

	it("restoreCounts가 주어지면 원문 복귀 시 이전까지 불러온 페이지 수만큼 이어서 복원한다", async () => {
		const storyOutlineV1 = vi.fn(async (input: { chapterSeq: string | null; afterSeq?: string | null; limit: number }) => {
			if (input.limit === 0) {
				return makeOutlineResponse("story-a", [], null);
			}
			if (!input.afterSeq) {
				return makeOutlineResponse(
					"story-a",
					[
						{ seq: "1", number: 1, words: "첫째" },
						{ seq: "2", number: 2, words: "둘째" },
					],
					"2",
				);
			}
			return makeOutlineResponse(
				"story-a",
				[
					{ seq: "3", number: 3, words: "셋째" },
					{ seq: "4", number: 4, words: "넷째" },
				],
				null,
			);
		});

		const story = makeStory("story-a");
		const app = {
			personaEpoch: 0,
			changes: 0,
			commands: { storyOutlineV1 },
		} as unknown as AppState;

		let outline!: ReturnType<typeof createOutline>;
		const stop = $effect.root(() => {
			outline = createOutline(
				app,
				() => story,
				() => ["0"],
				() => null,
				() => ({ chapters: { "0": 4 } }),
			);
		});

		try {
			flushSync();
			await settle();
			await settle();
			expect(outline.entriesOf("0").entries.map(e => e.seq)).toEqual(["1", "2", "3", "4"]);
			expect(outline.loadedCounts()).toEqual({ "0": 4 });
		} finally {
			stop();
		}
	});
});
