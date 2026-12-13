import { fireEvent, render, screen, waitFor, within } from "@testing-library/svelte";
import { afterEach, beforeEach, describe, expect, it } from "vitest";
import { nav } from "$/app/nav.svelte";
import { createIpcSceneBackend, createSceneStore } from "$/features/scene/sceneStore.svelte";
import { createFakeSettingsStore } from "$/features/settings/settingsStore";
import type { Person, SceneEvent_Serialize, StoryInfo_Serialize } from "$/ipc/bindings";
import { installInvokeMock, type MockInvokeController } from "$shared/ipc/mock";
import { toasts } from "$shared/stores/toast.svelte";
import App from "./App.svelte";

describe("AppShell & Sidebar", () => {
	let mock: MockInvokeController | null = null;

	beforeEach(() => {
		nav.reset({ page: "scene" });
		toasts.items = [];
	});

	afterEach(() => {
		mock?.restore();
		mock = null;
		toasts.items = [];
		nav.reset({ page: "scene" });
	});

	it("lists stories in the 1.0 Sidebar, opens a story scene on click, and navigates to Settings from the sidebar bottom", async () => {
		const stories: StoryInfo_Serialize[] = [
			{
				id: "story-1",
				title: "비 오는 날의 서점",
				persona: "persona-me",
				people: ["char-yuna"],
				preset: null,
				profile: null,
			},
			{
				id: "story-2",
				title: "옥상 벤치의 오후",
				persona: "persona-me",
				people: ["char-minji"],
				preset: null,
				profile: null,
			},
		];
		const people: Person[] = [
			{ id: "persona-me", kind: "persona", name: "나", card: {}, meta: {} },
			{ id: "char-yuna", kind: "character", name: "유나", card: {}, meta: {} },
			{ id: "char-minji", kind: "character", name: "민지", card: {}, meta: {} },
		];
		const eventsByStory: Record<string, SceneEvent_Serialize[]> = {
			"story-1": [
				{
					story: "story-1",
					seq: "1",
					at: "2026-12-13T09:00:00Z",
					realAt: "2026-12-13T09:00:00Z",
					channel: "scene",
					kind: "message",
					actor: "char-yuna",
					place: null,
					body: "유나가 서점 창가에서 손을 흔들었다.",
					meta: {},
					deleted: false,
					candidateCount: 1,
					chosenIndex: 0,
				},
			],
			"story-2": [
				{
					story: "story-2",
					seq: "1",
					at: "2026-12-13T10:00:00Z",
					realAt: "2026-12-13T10:00:00Z",
					channel: "scene",
					kind: "message",
					actor: "char-minji",
					place: null,
					body: "민지가 옥상 벤치에 앉아 미소 지었다.",
					meta: {},
					deleted: false,
					candidateCount: 1,
					chosenIndex: 0,
				},
			],
		};

		mock = installInvokeMock((cmd, args) => {
			switch (cmd) {
				case "list_stories":
					return stories;
				case "list_people":
					return people;
				case "list_scene":
					return eventsByStory[String(args?.story ?? "")] ?? [];
				case "list_bookmarks":
					return [];
				default:
					return [];
			}
		});

		const scene = createSceneStore(() => createIpcSceneBackend());
		const settings = createFakeSettingsStore();
		render(App, { props: { scene, settings } });

		const sidebar = screen.getByRole("complementary", { name: "앱 메뉴" });
		await waitFor(() =>
			expect(within(sidebar).getByRole("button", { name: /비 오는 날의 서점/ })).toBeInTheDocument(),
		);
		expect(within(sidebar).getByRole("button", { name: /옥상 벤치의 오후/ })).toBeInTheDocument();

		// Select second story in sidebar -> opens its scene
		await fireEvent.click(within(sidebar).getByRole("button", { name: /옥상 벤치의 오후/ }));
		await waitFor(() => expect(screen.getByText("민지가 옥상 벤치에 앉아 미소 지었다.")).toBeInTheDocument());

		// Open Settings via the 1.0 bottom gear icon button in Sidebar
		await fireEvent.click(within(sidebar).getByRole("button", { name: "설정" }));
		expect(screen.getByRole("heading", { name: "API 키" })).toBeInTheDocument();

		const settingsNav = screen.getByRole("navigation", { name: "설정 메뉴" });
		expect(within(settingsNav).getByRole("button", { name: "예산 관리" })).toBeInTheDocument();
		expect(within(settingsNav).getByRole("button", { name: "코어 플러그인" })).toBeInTheDocument();
		expect(within(settingsNav).getByRole("button", { name: "서재 가져오기" })).toBeInTheDocument();

		// Clicking a story from Settings opens that story's scene again
		await fireEvent.click(within(sidebar).getByRole("button", { name: /비 오는 날의 서점/ }));
		await waitFor(() => expect(screen.getByText("유나가 서점 창가에서 손을 흔들었다.")).toBeInTheDocument());
	});
});
