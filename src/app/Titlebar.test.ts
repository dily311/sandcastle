import { fireEvent, render, screen, waitFor } from "@testing-library/svelte";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import "$/lib/utils/i18n";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { nav } from "$/app/nav.svelte";
import { theme } from "$/app/theme.svelte";
import Titlebar from "$/app/Titlebar.svelte";
import { createIpcSceneBackend, createSceneStore } from "$/features/scene/sceneStore.svelte";
import type { StoryInfo_Serialize } from "$/ipc/bindings";
import { installInvokeMock, type MockInvokeController } from "$shared/ipc/mock";
import { ConfirmHost } from "$shared/ui";

describe("Titlebar", () => {
	let mock: MockInvokeController | null = null;
	const minimize = vi.fn().mockResolvedValue(undefined);
	const toggleMaximize = vi.fn().mockResolvedValue(undefined);
	const close = vi.fn().mockResolvedValue(undefined);

	beforeEach(() => {
		minimize.mockClear();
		toggleMaximize.mockClear();
		close.mockClear();
		vi.mocked(getCurrentWindow).mockReturnValue({
			label: "main",
			minimize,
			toggleMaximize,
			close,
		} as unknown as ReturnType<typeof getCurrentWindow>);
		theme.setting.isFrameless = true;
		nav.reset({ page: "scene" });
	});

	afterEach(() => {
		mock?.restore();
		mock = null;
	});

	it("renders drag regions and calls Tauri window API from minimize, maximize, and close buttons", async () => {
		const scene = createSceneStore(() => createIpcSceneBackend());
		const { container } = render(Titlebar, { props: { scene } });

		const header = container.querySelector("header.titlebar");
		expect(header).toHaveAttribute("data-tauri-drag-region");
		expect(container.querySelector(".drag")).toHaveAttribute("data-tauri-drag-region");

		await fireEvent.click(screen.getByRole("button", { name: "최소화" }));
		await fireEvent.click(screen.getByRole("button", { name: "최대화" }));
		await fireEvent.click(screen.getByRole("button", { name: "닫기" }));

		expect(minimize).toHaveBeenCalledTimes(1);
		expect(toggleMaximize).toHaveBeenCalledTimes(1);
		expect(close).toHaveBeenCalledTimes(1);
	});

	it("renames, pins, and deletes the active story via IPC commands from the title bar", async () => {
		let stories: StoryInfo_Serialize[] = [
			{
				id: "story-1",
				title: "서점 이야기",
				pinned: false,
				persona: "persona-me",
				people: ["char-yuna"],
				preset: null,
				profile: null,
			},
		];

		mock = installInvokeMock((cmd, args) => {
			switch (cmd) {
				case "list_stories":
					return stories.map((s) => ({ ...s, people: [...s.people] }));
				case "list_people":
					return [
						{ id: "persona-me", kind: "persona", name: "나", card: {}, meta: {} },
						{ id: "char-yuna", kind: "character", name: "유나", card: {}, meta: {} },
					];
				case "load_story_page":
					return { events: [], nextBefore: null };
				case "list_scene":
				case "list_bookmarks":
					return [];
				case "get_presence":
					return ["char-yuna"];
				case "rename_story": {
					const id = String(args?.story ?? "");
					const title = String(args?.title ?? "");
					stories = stories.map((s) => (s.id === id ? { ...s, title } : s));
					return null;
				}
				case "pin_story": {
					const id = String(args?.story ?? "");
					const pinned = Boolean(args?.pinned);
					stories = stories.map((s) => (s.id === id ? { ...s, pinned } : s));
					return null;
				}
				case "delete_story": {
					const id = String(args?.story ?? "");
					stories = stories.filter((s) => s.id !== id);
					return null;
				}
				default:
					return [];
			}
		});

		const scene = createSceneStore(() => createIpcSceneBackend());
		await scene.load();
		render(Titlebar, { props: { scene } });
		render(ConfirmHost);

		// Inline rename by clicking story title crumb
		await fireEvent.click(screen.getByRole("button", { name: "서점 이야기" }));
		const input = screen.getByLabelText("대화 이름") as HTMLInputElement;
		await fireEvent.input(input, { target: { value: "비 오는 서점" } });
		await fireEvent.keyDown(input, { key: "Enter" });

		await waitFor(() =>
			expect(mock!.calls.some((c) => c.cmd === "rename_story" && c.args?.title === "비 오는 서점")).toBe(true),
		);

		// Pin from action menu
		await fireEvent.click(screen.getByRole("button", { name: "대화 동작" }));
		await fireEvent.click(await screen.findByRole("menuitem", { name: "고정" }));
		await waitFor(() =>
			expect(mock!.calls.some((c) => c.cmd === "pin_story" && c.args?.pinned === true)).toBe(true),
		);

		// Delete from action menu + confirm dialog
		await fireEvent.click(screen.getByRole("button", { name: "대화 동작" }));
		await fireEvent.click(await screen.findByRole("menuitem", { name: "삭제" }));
		const confirmBtn = await screen.findByRole("button", { name: "삭제" });
		await fireEvent.click(confirmBtn);
		await waitFor(() =>
			expect(mock!.calls.some((c) => c.cmd === "delete_story" && c.args?.story === "story-1")).toBe(true),
		);
	});
});
