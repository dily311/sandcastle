import { fireEvent, render, screen, waitFor } from "@testing-library/svelte";
import { afterEach, beforeEach, describe, expect, it } from "vitest";
import "$/lib/utils/i18n";
import { nav } from "$/app/nav.svelte";
import { library } from "$/features/character/library.svelte";
import type { Character_Serialize, Persona_Serialize } from "$/ipc/bindings";
import { installInvokeMock, type MockInvokeController } from "$shared/ipc/mock";
import { toasts } from "$shared/stores/toast.svelte";
import { ConfirmHost } from "$shared/ui";
import PersonaPage from "./PersonaPage.svelte";

function makePersona(overrides: Partial<Persona_Serialize> = {}): Persona_Serialize {
	return {
		id: "p-1",
		name: "김유저",
		alias: "주인공",
		avatar: null,
		avatarFit: null,
		description: "호기심 많은 여행자",
		worldInfoIds: [],
		tags: ["여행"],
		color: "#4f46e5",
		isSystemDefault: false,
		createdAt: 1700000000,
		updatedAt: 1700000000,
		...overrides,
	};
}

describe("PersonaPage", () => {
	let mock: MockInvokeController | null = null;

	beforeEach(() => {
		library.loaded = false;
		library.personas = [];
		library.characters = [];
		library.stories = [];
		library.defaultPersonaId = null;
		toasts.items = [];
		nav.reset({ page: "persona" });
	});

	afterEach(() => {
		mock?.restore();
		mock = null;
		toasts.items = [];
	});

	it("renders personas, saves edits, sets default persona, and copies to character", async () => {
		let personas: Persona_Serialize[] = [
			makePersona({ id: "p-1", name: "김유저", alias: "주인공" }),
			makePersona({ id: "p-2", name: "탐정", alias: "서브", description: "추리 담당" }),
		];
		let defaultPersonaId = "p-1";

		mock = installInvokeMock((cmd, args) => {
			switch (cmd) {
				case "get_all_personas":
					return personas;
				case "get_all_characters":
					return [];
				case "list_library":
					return [];
				case "list_profiles":
					return [];
				case "list_stories":
					return [];
				case "get_conv_settings":
					return { defaultPersonaId };
				case "get_all_worldinfo_books":
					return [];
				case "update_persona": {
					const id = String(args?.id ?? "");
					const input = args?.input as { name: string; description: string };
					personas = personas.map((p) => (p.id === id ? { ...p, name: input.name, description: input.description } : p));
					return null;
				}
				case "set_system_default_persona": {
					const id = String(args?.id ?? "");
					if (id) defaultPersonaId = id;
					return null;
				}
				case "copy_persona_to_character": {
					const char: Character_Serialize = {
						id: "c-from-p",
						name: "김유저",
						avatar: null,
						cover: null,
						coverY: 50,
						avatarFit: null,
						profileImages: [],
						description: "호기심 많은 여행자",
						alternateDescriptions: [],
						firstMessage: null,
						alternateFirstMessage: [],
						exampleDialogue: null,
						systemPromptOverride: null,
						creatorNotes: null,
						worldInfoIds: [],
						color: "#4f46e5",
						tags: [],
						category: null,
						defaultPersonaId: null,
						defaultPromptPresetId: null,
						favorite: false,
						messageCount: 0,
						createdAt: 1700000000,
						updatedAt: 1700000000,
					};
					return char;
				}
				default:
					return [];
			}
		});

		const { rerender } = render(PersonaPage, { props: { personaId: "p-1" } });

		await waitFor(() => expect(screen.getByDisplayValue("김유저")).toBeInTheDocument());
		expect(screen.getByRole("button", { name: /탐정/ })).toBeInTheDocument();

		const nameInput = screen.getByDisplayValue("김유저");
		await fireEvent.input(nameInput, { target: { value: "김유저 수정" } });
		await fireEvent.click(screen.getByRole("button", { name: "저장" }));

		await waitFor(() => expect(mock!.calls.some((c) => c.cmd === "update_persona")).toBe(true));

		// Switch to second persona and set as default
		await fireEvent.click(screen.getByRole("button", { name: /탐정/ }));
		expect(nav.current).toEqual({ page: "persona", personaId: "p-2" });
		await rerender({ personaId: "p-2" });
		await waitFor(() => expect(screen.getByDisplayValue("탐정")).toBeInTheDocument());
		await fireEvent.click(screen.getByRole("button", { name: "기본으로" }));
		await waitFor(() => expect(mock!.calls.some((c) => c.cmd === "set_system_default_persona")).toBe(true));

		// Copy persona to character via overflow menu
		await fireEvent.click(screen.getByRole("button", { name: "더 보기" }));
		await fireEvent.click(await screen.findByRole("menuitem", { name: "캐릭터로 복사" }));
		await waitFor(() => expect(mock!.calls.some((c) => c.cmd === "copy_persona_to_character")).toBe(true));
	});

	it("deletes a persona after confirmation", async () => {
		const personas: Persona_Serialize[] = [makePersona({ id: "p-1", name: "지울 페르소나" })];

		mock = installInvokeMock((cmd) => {
			switch (cmd) {
				case "get_all_personas":
					return personas;
				case "get_all_characters":
				case "list_library":
				case "list_profiles":
				case "list_stories":
				case "get_all_worldinfo_books":
					return [];
				case "get_conv_settings":
					return { defaultPersonaId: null };
				case "delete_persona":
					return { id: "t-1", kind: "persona", label: "지울 페르소나", deletedAt: 1700000000 };
				default:
					return [];
			}
		});

		const { rerender } = render(PersonaPage, { props: { personaId: "p-1" } });
		render(ConfirmHost);

		await waitFor(() => expect(screen.getByDisplayValue("지울 페르소나")).toBeInTheDocument());
		await fireEvent.click(screen.getByRole("button", { name: "더 보기" }));
		await fireEvent.click(await screen.findByRole("menuitem", { name: "삭제" }));

		const confirmBtn = await screen.findByRole("button", { name: "삭제" });
		await fireEvent.click(confirmBtn);

		await waitFor(() => expect(mock!.calls.some((c) => c.cmd === "delete_persona")).toBe(true));
	});
});
