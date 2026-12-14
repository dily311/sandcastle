import { fireEvent, render, screen, waitFor, within } from "@testing-library/svelte";
import { afterEach, beforeEach, describe, expect, it } from "vitest";
import { nav } from "$/app/nav.svelte";
import { library } from "$/features/character/library.svelte";
import { createIpcSceneBackend, createSceneStore } from "$/features/scene/sceneStore.svelte";
import { createFakeSettingsStore } from "$/features/settings/settingsStore";
import type {
	Character_Serialize,
	Person,
	Persona_Serialize,
	SceneEvent_Serialize,
	StoryInfo_Serialize,
} from "$/ipc/bindings";
import { installInvokeMock, type MockInvokeController } from "$shared/ipc/mock";
import { toasts } from "$shared/stores/toast.svelte";
import App from "./App.svelte";

describe("AppShell & Sidebar", () => {
	let mock: MockInvokeController | null = null;

	beforeEach(() => {
		nav.reset({ page: "scene" });
		toasts.items = [];
		library.loaded = false;
		library.characters = [];
		library.personas = [];
		library.stories = [];
		library.defaultPersonaId = null;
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
				pinned: false,
				persona: "persona-me",
				people: ["char-yuna"],
				preset: null,
				profile: null,
			},
			{
				id: "story-2",
				title: "옥상 벤치의 오후",
				pinned: false,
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
					hidden: false,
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
					hidden: false,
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
				case "load_story_page":
					return { events: eventsByStory[String(args?.story ?? "")] ?? [], nextBefore: null };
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
			expect(within(sidebar).getByRole("button", { name: "비 오는 날의 서점" })).toBeInTheDocument(),
		);
		expect(within(sidebar).getByRole("button", { name: "옥상 벤치의 오후" })).toBeInTheDocument();

		// Select second story in sidebar -> opens its scene
		await fireEvent.click(within(sidebar).getByRole("button", { name: "옥상 벤치의 오후" }));
		await waitFor(() => expect(screen.getByText("민지가 옥상 벤치에 앉아 미소 지었다.")).toBeInTheDocument());

		// Open Settings via the 1.0 bottom gear icon button in Sidebar
		await fireEvent.click(within(sidebar).getByRole("button", { name: "설정" }));
		expect(screen.getByRole("heading", { name: "API 키" })).toBeInTheDocument();

		const settingsNav = screen.getByRole("navigation", { name: "설정 메뉴" });
		expect(within(settingsNav).getByRole("button", { name: "예산 관리" })).toBeInTheDocument();
		expect(within(settingsNav).getByRole("button", { name: "코어 플러그인" })).toBeInTheDocument();
		expect(within(settingsNav).getByRole("button", { name: "서재 가져오기" })).toBeInTheDocument();

		// Clicking a story from Settings opens that story's scene again
		await fireEvent.click(within(sidebar).getByRole("button", { name: "비 오는 날의 서점" }));
		await waitFor(() => expect(screen.getByText("유나가 서점 창가에서 손을 흔들었다.")).toBeInTheDocument());
	});

	it("follows 1.0 new-story flow: sidebar + opens character page, starting from character includes cast and uses persona-only flow", async () => {
		const yunaChar: Character_Serialize = {
			id: "char-yuna",
			name: "유나",
			avatar: null,
			cover: null,
			coverY: 50,
			avatarFit: null,
			profileImages: [],
			description: "서점 주인",
			alternateDescriptions: [],
			firstMessage: null,
			alternateFirstMessage: [],
			exampleDialogue: null,
			systemPromptOverride: null,
			creatorNotes: null,
			worldInfoIds: [],
			color: null,
			tags: [],
			category: null,
			defaultPersonaId: "persona-alt",
			defaultPromptPresetId: null,
			favorite: false,
			messageCount: 0,
			createdAt: 1700000000,
			updatedAt: 1700000000,
		};
		const personas: Persona_Serialize[] = [
			{
				id: "persona-me",
				name: "기본 나",
				alias: null,
				avatar: null,
				avatarFit: null,
				description: "",
				worldInfoIds: [],
				tags: [],
				color: "",
				isSystemDefault: true,
				createdAt: 1700000000,
				updatedAt: 1700000000,
			},
			{
				id: "persona-alt",
				name: "손님",
				alias: null,
				avatar: null,
				avatarFit: null,
				description: "",
				worldInfoIds: [],
				tags: [],
				color: "",
				isSystemDefault: false,
				createdAt: 1700000000,
				updatedAt: 1700000000,
			},
		];
		const stories: StoryInfo_Serialize[] = [];

		mock = installInvokeMock((cmd, args) => {
			switch (cmd) {
				case "list_stories":
					return [...stories];
				case "list_people":
					return [
						{ id: "persona-me", kind: "persona", name: "기본 나", card: {}, meta: {} },
						{ id: "persona-alt", kind: "persona", name: "손님", card: {}, meta: {} },
						{ id: "char-yuna", kind: "character", name: "유나", card: {}, meta: {} },
					];
				case "get_all_characters":
					return [yunaChar];
				case "get_all_personas":
					return personas;
				case "get_conv_settings":
					return { defaultPersonaId: "persona-me" };
				case "list_character_cast":
					return [
						{
							id: "cast-hana",
							characterId: "char-yuna",
							conversationId: null,
							name: "하나",
							description: "알바생",
							avatar: null,
							avatarFit: null,
							color: null,
							status: "",
							alwaysActive: false,
							keys: [],
							aliases: [],
							enabled: true,
							sortOrder: 0,
							updatedAt: 0,
						},
					];
				case "get_app_setting":
					return { selectedPreset: "", selectedApiProfile: "", selectedPersonaId: "" };
				case "create_story": {
					const created: StoryInfo_Serialize = {
						id: "story-new",
						title: String(args?.title ?? ""),
						pinned: false,
						persona: (args?.persona as string | null) ?? null,
						people: Array.isArray(args?.people) ? (args.people as string[]) : [],
						preset: (args?.preset as string | null) ?? null,
						profile: (args?.profile as string | null) ?? null,
					};
					stories.unshift(created);
					return created;
				}
				case "get_character_asset_version":
					return null;
				case "get_character_stats":
					return { characterId: "char-yuna", conversationCount: 0, messageCount: 0, totalTokens: 0, lastChatAt: null };
				default:
					return [];
			}
		});

		const scene = createSceneStore(() => createIpcSceneBackend());
		const settings = createFakeSettingsStore();
		render(App, { props: { scene, settings } });

		const sidebar = screen.getByRole("complementary", { name: "앱 메뉴" });
		// Sidebar + navigates to character page (like 1.0)
		await fireEvent.click(within(sidebar).getByRole("button", { name: "새 이야기" }));
		await waitFor(() => expect(nav.current.page).toBe("character"));

		// Open character detail and start story
		await fireEvent.click(await screen.findByRole("button", { name: "유나" }));
		await fireEvent.click(await screen.findByRole("button", { name: "대화 시작" }));

		// Multiple personas -> opens persona-only dialog with character's defaultPersonaId preselected, no character picker
		const dialog = await waitFor(() => {
			const el = document.querySelector("dialog[open]");
			expect(el).not.toBeNull();
			return el as HTMLElement;
		});
		const personaSelect = within(dialog).getByLabelText(/페르소나/) as HTMLSelectElement;
		expect(personaSelect.value).toBe("persona-alt");
		expect(within(dialog).queryByRole("button", { name: "출연진에 추가" })).toBeNull();

		await fireEvent.click(within(dialog).getByRole("button", { name: "만들기" }));

		await waitFor(() => expect(mock!.calls.filter((c) => c.cmd === "create_story")).toHaveLength(1));
		expect(mock!.calls.find((c) => c.cmd === "create_story")?.args).toMatchObject({
			persona: "persona-alt",
			people: ["char-yuna", "cast-hana"],
			preset: null,
		});
		await waitFor(() => expect(nav.current.page).toBe("scene"));
	});
});
