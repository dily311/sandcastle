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
	it("방의 그림은 그 이야기와 방으로 묻고, 화면 밖으로 나간 그림은 놓는다", async () => {
		const transport = createMockTransport();
		vi.spyOn(transport.commands, "storyPicturesV1").mockResolvedValue({ items: [{ seq: "7", atMs: "1700000000000", sha256: "secret", channel: "dm:yuna", chapterSeq: "1" }], next: null, total: 1 });
		const get = vi.spyOn(transport.commands, "blobGetV1").mockResolvedValue({ sha256: "secret", mimeType: "image/png", dataB64: "QQ==" } as never);
		const saved: string[] = [];
		window.SandcastleFiles = { save: name => void saved.push(name) };
		render(App, { transport });
		const aside = await screen.findByRole("complementary", { name: "이야기 정보" });
		await fireEvent.click(within(aside).getByRole("tab", { name: "이미지" }));
		const open = await within(aside).findByRole("button", { name: /크게 보기/ });
		const scoped = (input: { sha256: string; storyId?: string | null; channel?: string | null }) => input.sha256 === "secret";
		expect(get.mock.calls.filter(([input]) => scoped(input))).toEqual([]);

		const near = () => watching.filter(w => open.contains(w.element)).at(-1)!;
		near().tell(true);
		await waitFor(() => expect(open.querySelector("img")).not.toBeNull());
		expect(get.mock.calls.filter(([input]) => scoped(input)).map(([input]) => input)).toEqual([{ sha256: "secret", storyId: "story-root", channel: "dm:yuna" }]);

		near().tell(false);
		await waitFor(() => expect(open.querySelector("img")).toBeNull());

		await fireEvent.click(open);
		const dialog = await screen.findByRole("dialog");
		await waitFor(() => expect(dialog.querySelector("img")).not.toBeNull());
		await fireEvent.contextMenu(dialog.querySelector("img")!);
		await fireEvent.click(await screen.findByRole("menuitem", { name: "저장" }));
		await waitFor(() => expect(saved).toHaveLength(1));
		const asked = get.mock.calls.filter(([input]) => scoped(input)).map(([input]) => input);
		expect(asked).toHaveLength(3);
		for (const input of asked) expect(input).toMatchObject({ storyId: "story-root", channel: "dm:yuna" });
	});

	it("누른 이미지는 화면 전체의 뷰어로 열려, 화살표로 넘기고 누르면 커지고 바깥을 누르면 닫힌다", async () => {
		const transport = createMockTransport();
		const item = (seq: string, sha256: string) => ({ seq, atMs: "1700000000000", sha256, channel: "scene", chapterSeq: "1" });
		vi.spyOn(transport.commands, "storyPicturesV1").mockResolvedValue({ items: [item("8", "one"), item("7", "two")], next: null, total: 2 });
		const get = vi.spyOn(transport.commands, "blobGetV1").mockImplementation(async ({ sha256 }) => ({ sha256, mimeType: "image/png", dataB64: "QQ==" }) as never);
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
});
