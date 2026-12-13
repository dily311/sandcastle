import { fireEvent, render, screen, waitFor, within } from "@testing-library/svelte";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import "$/lib/utils/i18n";
import { library } from "$/features/character/library.svelte";
import type { Persona_Serialize } from "$/ipc/bindings";
import { installInvokeMock, type MockInvokeController } from "$shared/ipc/mock";
import { toasts } from "$shared/stores/toast.svelte";
import { nav } from "./nav.svelte";
import Sidebar from "./Sidebar.svelte";

describe("Sidebar navigation & persona switcher", () => {
	let mock: MockInvokeController | null = null;

	beforeEach(() => {
		library.loaded = false;
		library.personas = [];
		library.characters = [];
		library.stories = [];
		library.defaultPersonaId = null;
		toasts.items = [];
		nav.reset({ page: "scene" });
	});

	afterEach(() => {
		mock?.restore();
		mock = null;
		toasts.items = [];
	});

	it("shows 캐릭터, 페르소나, 로어북, 이미지 nav buttons and switches default persona", async () => {
		const personas: Persona_Serialize[] = [
			{
				id: "p-1",
				name: "기본 나",
				alias: "여행자",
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
				id: "p-2",
				name: "두번째 나",
				alias: "마법사",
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

		mock = installInvokeMock((cmd) => {
			switch (cmd) {
				case "get_all_personas":
					return personas;
				case "get_all_characters":
				case "list_library":
				case "list_profiles":
				case "list_stories":
					return [];
				case "get_conv_settings":
					return { defaultPersonaId: "p-1" };
				case "set_system_default_persona":
					return null;
				default:
					return [];
			}
		});

		render(Sidebar, {
			props: {
				stories: [],
				activeStoryId: null,
				onopen: vi.fn(),
			},
		});

		const navEl = screen.getByRole("navigation", { name: "화면" });
		await fireEvent.click(within(navEl).getByRole("button", { name: "캐릭터" }));
		expect(nav.current.page).toBe("character");

		await fireEvent.click(within(navEl).getByRole("button", { name: "페르소나" }));
		expect(nav.current.page).toBe("persona");

		await fireEvent.click(within(navEl).getByRole("button", { name: "로어북" }));
		expect(nav.current.page).toBe("lorebook");

		await fireEvent.click(within(navEl).getByRole("button", { name: "이미지" }));
		expect(nav.current.page).toBe("images");

		// Bottom persona switcher
		await waitFor(() => expect(screen.getByRole("button", { name: /기본 나/ })).toBeInTheDocument());
		await fireEvent.click(screen.getByRole("button", { name: /기본 나/ }));
		await fireEvent.click(await screen.findByRole("option", { name: /두번째 나/ }));
		await waitFor(() => expect(mock!.calls.some((c) => c.cmd === "set_system_default_persona")).toBe(true));
	});
});
