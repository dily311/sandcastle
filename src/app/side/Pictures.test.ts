import { cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/svelte";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { createMockTransport } from "$/lib/ipc/mockTransport";
import { toasts } from "$/ui/notices.svelte";
import { setNarrow } from "../../../vitest.setup";
import App from "../App.svelte";

/** Each lazy picture is told by hand whether it is near the screen. */
let watching: { element: Element; tell: (near: boolean) => void }[];
beforeEach(() => {
	history.replaceState(null, "", "#/story/story-root");
	localStorage.clear();
	setNarrow(false);
	watching = [];
	vi.stubGlobal(
		"IntersectionObserver",
		class {
			constructor(private callback: IntersectionObserverCallback) {}
			observe(element: Element) {
				watching.push({ element, tell: near => this.callback([{ isIntersecting: near, target: element } as unknown as IntersectionObserverEntry], this as unknown as IntersectionObserver) });
			}
			disconnect() {}
			unobserve() {}
		},
	);
	let made = 0;
	vi.stubGlobal("URL", class extends URL {
		static createObjectURL = () => `blob:${made++}`;
		static revokeObjectURL = () => {};
	});
});
afterEach(() => {
	cleanup();
	toasts.length = 0;
	delete window.SandcastleFiles;
	vi.unstubAllGlobals();
	vi.restoreAllMocks();
});

describe("이야기의 이미지 모음", () => {
	it("방의 그림은 썸네일에 blobThumbnailV1, 확대·저장에 blobGetV1을 쓰고 화면 밖으로 나간 그림은 놓는다", async () => {
		const transport = createMockTransport();
		vi.spyOn(transport.commands, "storyPicturesV1").mockResolvedValue({
			items: [{ seq: "7", sourceSeq: "7", sourceChapterSeq: "1", atMs: "1700000000000", sha256: "secret", channel: "dm:yuna", chapterSeq: "1" }],
			next: null,
			total: 1,
		});
		const thumb = vi.spyOn(transport.commands, "blobThumbnailV1").mockResolvedValue({ sha256: "secret", mimeType: "image/jpeg", byteLen: 1, dataB64: "QQ==" });
		const get = vi.spyOn(transport.commands, "blobGetV1").mockResolvedValue({ sha256: "secret", mimeType: "image/png", byteLen: 1, dataB64: "QQ==" });
		const saved: string[] = [];
		window.SandcastleFiles = { save: name => void saved.push(name) };
		render(App, { transport });
		const aside = await screen.findByRole("complementary", { name: "이야기 정보" }, { timeout: 10000 });
		await fireEvent.click(within(aside).getByRole("tab", { name: "이미지" }));
		const open = await within(aside).findByRole("button", { name: /크게 보기/ });
		const scoped = (input: { sha256: string; storyId?: string | null; channel?: string | null }) => input.sha256 === "secret";
		expect(thumb.mock.calls.filter(([input]) => scoped(input))).toEqual([]);
		expect(get.mock.calls.filter(([input]) => scoped(input))).toEqual([]);

		const near = () => watching.filter(w => open.contains(w.element)).at(-1)!;
		near().tell(true);
		await waitFor(() => expect(open.querySelector("img")).not.toBeNull());
		expect(thumb.mock.calls.filter(([input]) => scoped(input)).map(([input]) => input)).toEqual([{ sha256: "secret", storyId: "story-root", channel: "dm:yuna" }]);

		near().tell(false);
		await waitFor(() => expect(open.querySelector("img")).toBeNull());

		await fireEvent.click(open);
		const dialog = await screen.findByRole("dialog");
		await waitFor(() => expect(dialog.querySelector("img")).not.toBeNull());
		await fireEvent.contextMenu(dialog.querySelector("img")!);
		await fireEvent.click(await screen.findByRole("menuitem", { name: "저장" }));
		await waitFor(() => expect(saved).toHaveLength(1));
		const askedFull = get.mock.calls.filter(([input]) => scoped(input)).map(([input]) => input);
		expect(askedFull).toHaveLength(2);
		for (const input of askedFull) expect(input).toMatchObject({ storyId: "story-root", channel: "dm:yuna" });
	}, 15000);

	it("누른 이미지는 화면 전체의 뷰어로 열려, 화살표로 넘기고 누르면 커지고 바깥을 누르면 닫힌다", async () => {
		const transport = createMockTransport();
		const item = (seq: string, sha256: string) => ({ seq, sourceSeq: seq, sourceChapterSeq: "1", atMs: "1700000000000", sha256, channel: "scene", chapterSeq: "1" });
		vi.spyOn(transport.commands, "storyPicturesV1").mockResolvedValue({ items: [item("8", "one"), item("7", "two")], next: null, total: 2 });
		vi.spyOn(transport.commands, "blobThumbnailV1").mockImplementation(async ({ sha256 }) => ({ sha256, mimeType: "image/jpeg", byteLen: 1, dataB64: "QQ==" }));
		const get = vi.spyOn(transport.commands, "blobGetV1").mockImplementation(async ({ sha256 }) => ({ sha256, mimeType: "image/png", byteLen: 1, dataB64: "QQ==" }));
		render(App, { transport });
		const aside = within(await screen.findByRole("complementary", { name: "이야기 정보" }));
		await fireEvent.click(aside.getByRole("tab", { name: "이미지" }));
		await fireEvent.click(aside.getByRole("radio", { name: "이야기" }));
		await fireEvent.click((await aside.findAllByRole("button", { name: /크게 보기/ }))[0]);
		const dialog = await screen.findByRole("dialog");
		const viewer = within(dialog);
		expect(viewer.getByText("1 / 2")).toBeInTheDocument();
		await fireEvent.keyDown(window, { key: "ArrowRight" });
		expect(await viewer.findByText("2 / 2")).toBeInTheDocument();
		await waitFor(() => expect(get.mock.calls.map(([input]) => input.sha256)).toContain("two"));
		await fireEvent.click(viewer.getByRole("button", { name: "다음 이미지" }));
		expect(await viewer.findByText("1 / 2")).toBeInTheDocument();

		const paper = viewer.getByRole("button", { name: "확대" });
		await waitFor(() => expect(paper.querySelector("img")).not.toBeNull());
		vi.spyOn(paper.querySelector("img")!, "getBoundingClientRect").mockReturnValue(new DOMRect(0, 0, 300, 200));
		HTMLElement.prototype.scrollTo ??= () => {};
		await fireEvent.click(paper);
		expect(paper).toHaveAttribute("aria-pressed", "true");
		expect(paper).toHaveStyle({ width: "600px" });
		await fireEvent.click(paper);
		expect(paper).toHaveAttribute("aria-pressed", "false");

		await fireEvent.click(paper.parentElement!);
		await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
	});

	it("원문 앵커가 없는 이전 삽화는 원문 이동과 이 챕터 담기를 비활성화하고, 챕터 필터를 storyPicturesV1에 전달한다", async () => {
		const transport = createMockTransport();
		vi.spyOn(transport.commands, "chapterListV1").mockResolvedValue([
			{ seq: "5", uid: "ch-5", afterSeq: "2", title: "2장 재회", atMs: "1700000000000", autoGenerated: false },
		]);
		const pics = vi.spyOn(transport.commands, "storyPicturesV1").mockResolvedValue({
			items: [
				{ seq: "10", sourceSeq: null, sourceChapterSeq: null, atMs: "1700000000000", sha256: "legacy-sha", channel: "notice:illustrations", chapterSeq: "5" },
				{ seq: "9", sourceSeq: "4", sourceChapterSeq: "5", atMs: "1700000000000", sha256: "anchored-sha", channel: "scene", chapterSeq: "5" },
			],
			next: null,
			total: 2,
		});
		vi.spyOn(transport.commands, "blobThumbnailV1").mockImplementation(async ({ sha256 }) => ({ sha256, mimeType: "image/jpeg", byteLen: 1, dataB64: "QQ==" }));
		vi.spyOn(transport.commands, "blobGetV1").mockImplementation(async ({ sha256 }) => ({ sha256, mimeType: "image/png", byteLen: 1, dataB64: "QQ==" }));
		render(App, { transport });
		const aside = within(await screen.findByRole("complementary", { name: "이야기 정보" }));
		await fireEvent.click(aside.getByRole("tab", { name: "이미지" }));
		await fireEvent.click(aside.getByRole("radio", { name: "이야기" }));

		// Open legacy unanchored illustration
		const buttons = await aside.findAllByRole("button", { name: /크게 보기/ });
		await fireEvent.click(buttons[0]);
		const dialog = await screen.findByRole("dialog");
		await fireEvent.click(within(dialog).getByRole("button", { name: "이미지 메뉴" }));
		const openMenu = await screen.findByRole("menuitem", { name: "이 장면으로 이동" });
		const addChapterMenu = await screen.findByRole("menuitem", { name: "이 챕터 담기" });
		expect(openMenu).toBeDisabled();
		expect(addChapterMenu).toBeDisabled();

		// Close viewer and filter by chapter "5"
		await fireEvent.click(within(dialog).getByRole("button", { name: "닫기" }));
		await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
		const chapterPicker = await aside.findByRole("button", { name: /챕터 필터/ });
		await fireEvent.click(chapterPicker);
		await fireEvent.click(await screen.findByRole("option", { name: /2장 재회/ }));
		await waitFor(() => expect(pics).toHaveBeenCalledWith("story-root", null, expect.any(Number), "5"));
	});

	it("없는 그림에는 자리 표시와 다시 확인 버튼을 두고 누르면 다시 불러온다", async () => {
		const transport = createMockTransport();
		vi.spyOn(transport.commands, "storyPicturesV1").mockResolvedValue({
			items: [{ seq: "9", sourceSeq: "4", sourceChapterSeq: "0", atMs: "1700000000000", sha256: "missing-sha", channel: "scene", chapterSeq: "0" }],
			next: null,
			total: 1,
		});
		const thumb = vi
			.spyOn(transport.commands, "blobThumbnailV1")
			.mockRejectedValueOnce({ code: "BLOB_NOT_FOUND", message: "missing", retryable: false })
			.mockResolvedValueOnce({ sha256: "missing-sha", mimeType: "image/jpeg", byteLen: 1, dataB64: "QQ==" });
		render(App, { transport });
		const aside = await screen.findByRole("complementary", { name: "이야기 정보" }, { timeout: 10000 });
		await fireEvent.click(within(aside).getByRole("tab", { name: "이미지" }));
		const open = await within(aside).findByRole("button", { name: /크게 보기/ });
		const near = () => watching.filter(w => open.contains(w.element)).at(-1)!;
		near().tell(true);

		const retry = await within(aside).findByRole("button", { name: "다시 확인" });
		await fireEvent.click(retry);
		await waitFor(() => expect(open.querySelector("img")).not.toBeNull());
		expect(thumb).toHaveBeenCalledTimes(2);
	});
});
