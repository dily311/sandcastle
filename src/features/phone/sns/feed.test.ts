import { beforeEach, describe, expect, it, vi } from "vitest";
import type { SnsPost } from "$ipc/bindings";

const { list, refresh, like } = vi.hoisted(() => ({ list: vi.fn(), refresh: vi.fn(), like: vi.fn() }));
vi.mock("$shared/ipc/client", () => ({
	call: (p: unknown) => p,
	commands: { listSnsPosts: list, snsRefresh: refresh, setSnsPostLiked: like },
}));
import { snsFeed } from "./feed.svelte";

const owner = { kind: "persona" as const, id: "me", host: "a" };
const other = { ...owner, host: "b" };
const post = { id: "post", app: "instagram", ownerKind: "persona", ownerId: "me", hostConversationId: "a" } as SnsPost;

function deferred<T>() {
	let resolve!: (value: T) => void;
	const promise = new Promise<T>((done) => (resolve = done));
	return { resolve, promise };
}

beforeEach(() => {
	vi.resetAllMocks();
	list.mockResolvedValue([]);
});

describe("대화방 SNS 다시 열기", () => {
	it.each(["instagram", "x", "threadic"] as const)("%s는 저장한 글을 다시 읽고 AI를 호출하지 않는다", async (app) => {
		await snsFeed.load(other, app);
		list.mockResolvedValueOnce([{ ...post, app }]);
		await snsFeed.load(owner, app);
		expect(list).toHaveBeenLastCalledWith(app, "persona", "me", "a");
		expect(snsFeed.posts.map((p) => p.id)).toEqual(["post"]);
		expect(refresh).not.toHaveBeenCalled();
	});

	it("생성 중 다른 방을 보고 돌아와도 새 글이 한 번만 보인다", async () => {
		await snsFeed.load(owner);
		const result = deferred<SnsPost[]>();
		refresh.mockReturnValueOnce(result.promise);
		const pending = snsFeed.refresh();
		await snsFeed.load(other);
		list.mockResolvedValueOnce([post]);
		await snsFeed.load(owner);
		result.resolve([post]);
		await pending;
		expect(snsFeed.posts.map((p) => p.id)).toEqual(["post"]);
	});

	it("이전 방의 좋아요 응답을 새 방에 넣지 않는다", async () => {
		list.mockResolvedValueOnce([post]);
		await snsFeed.load(owner);
		const result = deferred<SnsPost>();
		like.mockReturnValueOnce(result.promise);
		const pending = snsFeed.like(post);
		await snsFeed.load(other);
		result.resolve({ ...post, liked: true });
		await pending;
		expect(snsFeed.posts).toEqual([]);
	});
});
