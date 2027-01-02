import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type { commands as Commands } from "$/lib/bindings";
import { createPictures } from "./pictures";

type Answer = { sha256: string; mimeType: string; dataB64: string };
/** A backend whose reads stay open until the test answers them. */
function backend() {
	const asks: { sha256: string; storyId?: string | null; channel?: string | null; answer: (bytes?: string) => void; fail: () => void }[] = [];
	const blobGetV1 = vi.fn(
		(input: { sha256: string; storyId?: string | null; channel?: string | null }) =>
			new Promise<Answer>((done, fail) => asks.push({ ...input, answer: (bytes = "QUFB") => done({ sha256: input.sha256, mimeType: "image/png", dataB64: bytes }), fail: () => fail(new Error("gone")) })),
	);
	return { commands: { blobGetV1 } as unknown as typeof Commands, blobGetV1, asks };
}
const settle = () => new Promise(done => setTimeout(done, 0));

let made: string[];
let revoked: string[];
beforeEach(() => {
	made = [];
	revoked = [];
	vi.stubGlobal(
		"URL",
		class extends URL {
			static createObjectURL = () => {
				const url = `blob:${made.length}`;
				made.push(url);
				return url;
			};
			static revokeObjectURL = (url: string) => void revoked.push(url);
		},
	);
});
afterEach(() => vi.unstubAllGlobals());

describe("그림 빌려 쓰기", () => {
	it("보이는 그림을 먼저 읽고, 대기 중 승격·취소와 같은 순위의 순서를 지킨다", async () => {
		const { commands, asks } = backend();
		const pictures = createPictures(commands, () => 0, { reading: 1 });
		pictures.acquire("running");
		pictures.acquire("buffer");
		pictures.acquire("promoted");
		pictures.acquire("gone", {}, { priority: "high" }).release();
		pictures.acquire("visible", {}, { priority: "high" });
		pictures.acquire("promoted", {}, { priority: "high" });
		pictures.acquire("later");
		for (const [i, name] of ["running", "visible", "promoted", "buffer", "later"].entries()) {
			expect(asks[i].sha256).toBe(name);
			asks[i].answer();
			await settle();
		}
		expect(asks).toHaveLength(5);
		pictures.destroy();
	});

	it("같은 그림을 함께 기다리고, 돌려주기를 두 번 해도 한 번으로 센다", async () => {
		const { commands, blobGetV1, asks } = backend();
		const pictures = createPictures(commands, () => 0, { idleEntries: 0 });
		const one = pictures.acquire("a");
		const two = pictures.acquire("a");
		expect(pictures.stats().entries).toBe(1);
		await settle();
		expect(blobGetV1).toHaveBeenCalledTimes(1);
		asks[0].answer();
		expect(await one.url).toBe(await two.url);
		one.release();
		one.release();
		expect(revoked).toEqual([]);
		two.release();
		expect(revoked).toEqual(["blob:0"]);
	});

	it("쓰는 그림은 자리가 모자라도 버리지 않고, 아무도 안 쓰는 오래된 그림부터 버린다", async () => {
		const { commands, asks } = backend();
		const pictures = createPictures(commands, () => 0, { idleEntries: 1, reading: 10 });
		const held = ["a", "b", "c"].map(sha => pictures.acquire(sha));
		await settle();
		for (const ask of asks) ask.answer();
		const urls = await Promise.all(held.map(lease => lease.url));
		held[1].release();
		held[2].release();
		expect(revoked).toEqual([urls[1]]);
		expect(pictures.stats()).toMatchObject({ entries: 2, idle: 1 });
		expect(revoked).not.toContain(urls[0]);
	});

	it("바이트 한도를 넘는 쉬는 그림은 버린다", async () => {
		const { commands, asks } = backend();
		const pictures = createPictures(commands, () => 0, { idleBytes: 4 });
		const a = pictures.acquire("a");
		const b = pictures.acquire("b");
		await settle();
		asks.forEach(ask => ask.answer());
		const [first] = await Promise.all([a.url, b.url]);
		a.release();
		expect(revoked).toEqual([]);
		b.release();
		expect(revoked).toEqual([first]);
	});

	it("다 끝낸 뒤 늦게 온 답은 주소를 만들지 않고, 끝내기를 두 번 해도 괜찮다", async () => {
		const { commands, asks } = backend();
		const pictures = createPictures(commands);
		const late = pictures.acquire("late");
		const done = pictures.acquire("done");
		await settle();
		asks[1].answer();
		const url = await done.url;
		pictures.destroy();
		pictures.destroy();
		expect(revoked).toEqual([url]);
		asks[0].answer();
		expect(await late.url).toBeNull();
		await settle();
		expect(made).toEqual([url]);
		late.release();
		await expect(pictures.acquire("new").url).resolves.toBeNull();
	});

	it("먼저 실패한 읽기는 같은 그림의 새 읽기를 지우지 않는다", async () => {
		const { commands, asks } = backend();
		const pictures = createPictures(commands, () => 0, { idleEntries: 0 });
		const old = pictures.acquire("a");
		await settle();
		old.release();
		const fresh = pictures.acquire("a");
		await settle();
		expect(asks).toHaveLength(2);
		asks[0].fail();
		await settle();
		expect(pictures.stats().entries).toBe(1);
		asks[1].answer();
		expect(await fresh.url).toBe("blob:0");
		expect(pictures.acquire("a").url).toBe(fresh.url);
	});

	it("한 번에 네 개까지만 읽고, 시작 전에 돌려준 것은 묻지 않는다", async () => {
		const { commands, blobGetV1, asks } = backend();
		const pictures = createPictures(commands);
		const leases = Array.from({ length: 20 }, (_, i) => pictures.acquire(`p${i}`));
		await settle();
		expect(blobGetV1).toHaveBeenCalledTimes(4);
		for (const lease of leases.slice(10)) lease.release();
		for (let answered = 0; answered < asks.length; ) {
			for (const ask of asks.slice(answered)) ask.answer();
			answered = asks.length;
			await settle();
			expect(pictures.stats().reading).toBeLessThanOrEqual(4);
		}
		expect(blobGetV1).toHaveBeenCalledTimes(10);
		expect(asks.map(ask => ask.sha256)).toEqual(leases.slice(0, 10).map((_, i) => `p${i}`));
		for (const lease of leases.slice(10)) expect(await lease.url).toBeNull();
	});

	it("이야기의 그림은 볼 수 있는 사람이 바뀌면 바로 버리고, 그 뒤 돌려주기는 아무것도 하지 않는다", async () => {
		const { commands, asks } = backend();
		let epoch = 0;
		const pictures = createPictures(commands, () => epoch);
		const shared = pictures.acquire("a");
		const room = pictures.acquire("a", { storyId: "s", channel: "dm:yuna" });
		await settle();
		asks.forEach(ask => ask.answer());
		const [sharedUrl, roomUrl] = await Promise.all([shared.url, room.url]);
		epoch++;
		pictures.forget();
		expect(revoked).toEqual([roomUrl]);
		room.release();
		shared.release();
		expect(revoked).toEqual([roomUrl]);
		expect(await pictures.url("a")).toBe(sharedUrl);
	});

	it("작은 그림과 큰 그림은 따로 둔다", async () => {
		const { commands, blobGetV1, asks } = backend();
		const pictures = createPictures(commands);
		pictures.acquire("a", {}, { thumbnail: true });
		pictures.acquire("a");
		await settle();
		expect(blobGetV1).toHaveBeenCalledTimes(2);
		asks.forEach(ask => ask.answer());
	});

	it("썸네일 요청은 blobThumbnailV1을 우선 사용하고, 일반 오류 시 blobGetV1으로 폴백하며 권한 오류에는 폴백하지 않는다", async () => {
		const blobThumbnailV1 = vi
			.fn()
			.mockResolvedValueOnce({ sha256: "t1", mimeType: "image/jpeg", byteLen: 3, dataB64: "QUFB" })
			.mockRejectedValueOnce({ code: "EPUB_IO_ERROR", message: "decode failed", retryable: false })
			.mockRejectedValueOnce({ code: "UNAUTHORIZED", message: "denied", retryable: false });
		const blobGetV1 = vi
			.fn()
			.mockResolvedValue({ sha256: "t2", mimeType: "image/png", byteLen: 3, dataB64: "QUFB" });
		const pictures = createPictures({ blobThumbnailV1, blobGetV1 } as unknown as typeof Commands);

		const okUrl = await pictures.url("t1", { storyId: "s", channel: "scene" }, { thumbnail: true });
		expect(okUrl).toBe("blob:0");
		expect(blobThumbnailV1).toHaveBeenCalledTimes(1);
		expect(blobGetV1).toHaveBeenCalledTimes(0);

		const fallbackUrl = await pictures.url("t2", { storyId: "s", channel: "scene" }, { thumbnail: true });
		expect(fallbackUrl).toBe("blob:1");
		expect(blobThumbnailV1).toHaveBeenCalledTimes(2);
		expect(blobGetV1).toHaveBeenCalledTimes(1);

		const deniedUrl = await pictures.url("t3", { storyId: "s", channel: "scene" }, { thumbnail: true });
		expect(deniedUrl).toBeNull();
		expect(blobThumbnailV1).toHaveBeenCalledTimes(3);
		expect(blobGetV1).toHaveBeenCalledTimes(1);
	});
});
