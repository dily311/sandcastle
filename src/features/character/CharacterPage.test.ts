import { fireEvent, render, screen, waitFor } from "@testing-library/svelte";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import "$/lib/utils/i18n";
import { nav } from "$/app/nav.svelte";
import type { Character_Serialize, Persona_Serialize, StoryInfo_Serialize } from "$/ipc/bindings";
import { installInvokeMock, type MockInvokeController } from "$shared/ipc/mock";
import { toasts } from "$shared/stores/toast.svelte";
import CharacterPage from "./CharacterPage.svelte";
import { library } from "./library.svelte";

function makeCharacter(overrides: Partial<Character_Serialize> = {}): Character_Serialize {
	return {
		id: "c-1",
		name: "유나",
		avatar: null,
		cover: null,
		coverY: 50,
		avatarFit: null,
		profileImages: [],
		description: "조용한 서점을 지키는 캐릭터",
		alternateDescriptions: [],
		firstMessage: "어서 오세요, {{user}}님.",
		alternateFirstMessage: [],
		exampleDialogue: null,
		systemPromptOverride: null,
		creatorNotes: "테스트 메모",
		worldInfoIds: [],
		color: "#2563eb",
		tags: ["일상", "서점"],
		category: null,
		defaultPersonaId: null,
		defaultPromptPresetId: null,
		favorite: false,
		messageCount: 0,
		createdAt: 1700000000,
		updatedAt: 1700000000,
		...overrides,
	};
}

describe("CharacterPage", () => {
	let mock: MockInvokeController | null = null;

	beforeEach(() => {
		library.loaded = false;
		library.characters = [];
		library.personas = [];
		library.stories = [];
		library.images = {};
		toasts.items = [];
		nav.reset({ page: "character" });
	});

	afterEach(() => {
		mock?.restore();
		mock = null;
		toasts.items = [];
	});

	it("renders character list and opens detail view with stories and gallery with ZIP asset upload", async () => {
		const chars = [makeCharacter()];
		const stories: StoryInfo_Serialize[] = [
			{ id: "story-1", title: "비 오는 날의 대화", pinned: false, persona: "p-1", people: ["c-1"], preset: null, profile: null },
		];

		mock = installInvokeMock((cmd) => {
			switch (cmd) {
				case "get_all_characters":
					return chars;
				case "get_all_personas":
					return [];
				case "list_library":
				case "list_profiles":
				case "get_all_worldinfo_books":
				case "list_character_images":
				case "list_all_images":
					return [];
				case "get_character_asset_version":
					return null;
				case "list_stories":
					return stories;
				case "get_conv_settings":
					return { defaultPersonaId: null };
				case "get_character_stats":
					return {
						characterId: "c-1",
						conversationCount: 1,
						messageCount: 12,
						totalTokens: 2400,
						lastChatAt: 1700000000,
					};
				default:
					return [];
			}
		});

		const onStartStory = vi.fn();
		const { rerender } = render(CharacterPage, { props: { onStartStory } });

		await waitFor(() => expect(screen.getByRole("button", { name: "유나" })).toBeInTheDocument());

		// Open character detail
		await rerender({ charId: "c-1", onStartStory });
		await waitFor(() => expect(screen.getByRole("heading", { name: "유나" })).toBeInTheDocument());

		// Stories tab shows linked 2.0 story
		await fireEvent.click(screen.getByRole("tab", { name: /채팅 목록/ }));
		await waitFor(() => expect(screen.getByText("비 오는 날의 대화")).toBeInTheDocument());

		// Gallery tab has Photos + Assets (Segmented radios), with ZIP upload in Assets and no generated tab
		await fireEvent.click(screen.getByRole("tab", { name: /갤러리/ }));
		await waitFor(() => expect(screen.getByRole("radio", { name: /캐릭터 이미지/ })).toBeInTheDocument());
		const assetsTab = screen.getByRole("radio", { name: /에셋 관리/ });
		expect(assetsTab).toBeInTheDocument();
		expect(screen.queryByRole("radio", { name: /생성한 이미지/ })).not.toBeInTheDocument();
		await fireEvent.click(assetsTab);
		expect(screen.getByRole("button", { name: "ZIP" })).toBeInTheDocument();

		// Start story button invokes callback
		await fireEvent.click(screen.getByRole("button", { name: "새 대화" }));
		expect(onStartStory).toHaveBeenCalledWith("c-1");
	});

	it("converts a character to a persona via copy_character_to_persona", async () => {
		const chars = [makeCharacter()];
		mock = installInvokeMock((cmd) => {
			switch (cmd) {
				case "get_all_characters":
					return chars;
				case "get_all_personas":
				case "list_library":
				case "list_profiles":
				case "list_stories":
				case "get_all_worldinfo_books":
				case "list_character_images":
					return [];
				case "get_character_asset_version":
					return null;
				case "get_conv_settings":
					return { defaultPersonaId: null };
				case "get_character_stats":
					return null;
				case "copy_character_to_persona": {
					const persona: Persona_Serialize = {
						id: "p-copied",
						name: "유나",
						alias: null,
						avatar: null,
						avatarFit: null,
						description: "조용한 서점을 지키는 캐릭터",
						worldInfoIds: [],
						tags: ["일상", "서점"],
						color: "#2563eb",
						isSystemDefault: false,
						createdAt: 1700000000,
						updatedAt: 1700000000,
					};
					return persona;
				}
				default:
					return [];
			}
		});

		render(CharacterPage, { props: { charId: "c-1" } });

		await waitFor(() => expect(screen.getByRole("heading", { name: "유나" })).toBeInTheDocument());
		await fireEvent.click(screen.getByRole("button", { name: /더 보기/ }));
		const copyMenuItem = await screen.findByRole("menuitem", { name: "페르소나로 복사" });
		await fireEvent.click(copyMenuItem);

		await waitFor(() => expect(mock!.calls.some((c) => c.cmd === "copy_character_to_persona")).toBe(true));
		await waitFor(() => expect(library.personas.some((p) => p.id === "p-copied")).toBe(true));
		expect(toasts.items.length).toBeGreaterThan(0);
	});
});
