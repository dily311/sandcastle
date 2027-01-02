import { beforeEach, describe, expect, it, vi } from "vitest";
import type { ReadAnnotationV1_Serialize as Annotation, commands as Commands } from "$/lib/bindings";
import { toasts } from "$/ui/notices.svelte";
import { createMarks } from "./marks.svelte";

function ann(overrides: Partial<Annotation>): Annotation {
	return {
		id: "ann-1",
		storyId: "story-1",
		viewerId: "persona-a",
		eventSeq: "3",
		kind: "bookmark",
		startOffset: null,
		endOffset: null,
		color: "amber",
		note: "재회 장면",
		createdAtMs: "1000",
		updatedAtMs: "1000",
		...overrides,
	};
}

beforeEach(() => {
	toasts.length = 0;
});

describe("독자 범위 북마크 저장소 (marks.svelte.ts)", () => {
	it("composite key(namespace::personaEpoch::viewerId::storyId)로 격리하고 readAnnotationsListV1에서 불러온다", async () => {
		let namespace = "host:local";
		let personaEpoch = 1;
		const readAnnotationsListV1 = vi.fn(async (storyId: string, viewerId: string) => [
			ann({ id: `${namespace}-${viewerId}-${storyId}`, storyId, viewerId, eventSeq: "5", note: `${viewerId}의 메모` }),
		]);
		const commands = { readAnnotationsListV1 } as unknown as typeof Commands;
		const marks = createMarks(
			commands,
			() => ({ expectedVisibilityEpoch: "1", expectedRestoreGeneration: "1" }),
			() => ({ namespace, personaEpoch }),
		);

		await marks.load("story-1", "persona-a");
		expect(readAnnotationsListV1).toHaveBeenCalledWith("story-1", "persona-a", "bookmark");
		expect(marks.of("story-1", "persona-a")).toEqual([{ id: "host:local-persona-a-story-1", seq: "5", text: "persona-a의 메모" }]);
		// Different viewer / null viewer / different story must never see persona-a's bookmarks
		expect(marks.of("story-1", "persona-b")).toEqual([]);
		expect(marks.of("story-1", null)).toEqual([]);
		expect(marks.of("story-2", "persona-a")).toEqual([]);

		// Switching namespace isolates cache cleanly
		namespace = "remote:host-2";
		expect(marks.of("story-1", "persona-a")).toEqual([]);
		await marks.load("story-1", "persona-a");
		expect(marks.of("story-1", "persona-a")).toEqual([{ id: "remote:host-2-persona-a-story-1", seq: "5", text: "persona-a의 메모" }]);

		// Bumping personaEpoch isolates cache cleanly
		personaEpoch = 2;
		expect(marks.of("story-1", "persona-a")).toEqual([]);
	});

	it("turnOver()는 캐시를 즉시 비우고 진행 중이던 이전 세대 응답을 폐기한다", async () => {
		let personaEpoch = 1;
		let resolveSlow!: (list: Annotation[]) => void;
		const readAnnotationsListV1 = vi.fn(
			() =>
				new Promise<Annotation[]>(resolve => {
					resolveSlow = resolve;
				}),
		);
		const commands = { readAnnotationsListV1 } as unknown as typeof Commands;
		const marks = createMarks(
			commands,
			() => ({ expectedVisibilityEpoch: "1", expectedRestoreGeneration: "1" }),
			() => ({ namespace: "host:local", personaEpoch }),
		);

		const pending = marks.load("story-1", "persona-a");
		// Persona switch triggers turnOver() immediately while request is in flight
		personaEpoch++;
		marks.turnOver();
		expect(marks.of("story-1", "persona-a")).toEqual([]);

		// Late response arrives after turnOver() -> must be dropped
		resolveSlow([ann({ id: "stale-ann", note: "이전 독자 북마크" })]);
		await pending;
		expect(marks.of("story-1", "persona-a")).toEqual([]);
	});

	it("같은 키에 대한 두 로드 요청이 뒤바뀌어 도착하면 이전 세대 응답을 버린다", async () => {
		const resolvers: Array<(list: Annotation[]) => void> = [];
		const readAnnotationsListV1 = vi.fn(
			() =>
				new Promise<Annotation[]>(resolve => {
					resolvers.push(resolve);
				}),
		);
		const commands = { readAnnotationsListV1 } as unknown as typeof Commands;
		const marks = createMarks(commands);

		const first = marks.load("story-1", "persona-a");
		const second = marks.load("story-1", "persona-a");

		// Second resolves first with newer data
		resolvers[1]([ann({ id: "newer", eventSeq: "9", note: "최신 북마크" })]);
		await second;
		expect(marks.of("story-1", "persona-a")).toEqual([{ id: "newer", seq: "9", text: "최신 북마크" }]);

		// First resolves late -> must be dropped
		resolvers[0]([ann({ id: "older", eventSeq: "2", note: "오래된 북마크" })]);
		await first;
		expect(marks.of("story-1", "persona-a")).toEqual([{ id: "newer", seq: "9", text: "최신 북마크" }]);
	});
});
