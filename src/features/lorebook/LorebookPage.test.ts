import { fireEvent, render, screen, waitFor } from "@testing-library/svelte";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import "$/lib/utils/i18n";
import { nav } from "$/app/nav.svelte";
import { library } from "$/features/character/library.svelte";
import type { WorldInfoBook_Serialize, WorldInfoEntry } from "$/ipc/bindings";
import { installInvokeMock, type MockInvokeController } from "$shared/ipc/mock";
import { toasts } from "$shared/stores/toast.svelte";
import BookPicker from "./BookPicker.svelte";
import LorebookPage from "./LorebookPage.svelte";
import { lorebook } from "./lorebook.svelte";

describe("LorebookPage & BookPicker", () => {
	let mock: MockInvokeController | null = null;

	beforeEach(() => {
		lorebook.loaded = false;
		lorebook.books = [];
		lorebook.entries = {};
		library.loaded = false;
		library.characters = [];
		library.personas = [];
		library.stories = [];
		toasts.items = [];
		nav.reset({ page: "lorebook" });
	});

	afterEach(() => {
		mock?.restore();
		mock = null;
		toasts.items = [];
	});

	it("renders lorebook list, opens a book, and opens a new draft entry", async () => {
		const books: WorldInfoBook_Serialize[] = [
			{
				id: "b-1",
				name: "마법 세계관",
				description: "원소 마법 체계",
				createdAt: 1700000000,
				updatedAt: 1700000000,
			},
		];
		const entries: WorldInfoEntry[] = [
			{
				id: "e-1",
				bookId: "b-1",
				keys: ["마나"],
				secondaryKeys: [],
				content: "마법의 근원 에너지",
				enabled: true,
				priority: 100,
				constant: false,
				comment: "마나 설정",
				category: "기초",
			},
		];

		mock = installInvokeMock((cmd) => {
			switch (cmd) {
				case "get_all_worldinfo_books":
					return books;
				case "worldinfo_entry_counts":
					return [{ bookId: "b-1", entries: entries.length, enabled: entries.filter((e) => e.enabled).length }];
				case "get_worldinfo_entries":
					return entries;
				case "get_all_characters":
				case "get_all_personas":
				case "list_library":
				case "list_profiles":
				case "list_stories":
					return [];
				case "get_conv_settings":
					return { defaultPersonaId: null };
				default:
					return [];
			}
		});

		const { rerender } = render(LorebookPage);

		await waitFor(() => expect(screen.getByText("마법 세계관")).toBeInTheDocument());

		await rerender({ bookId: "b-1" });
		await waitFor(() => expect(screen.getByText("마나 설정")).toBeInTheDocument());

		const beforeCount = lorebook.entries["b-1"]?.length ?? 0;
		await fireEvent.click(screen.getByRole("button", { name: "항목 추가" }));
		await waitFor(() => expect((lorebook.entries["b-1"]?.length ?? 0)).toBe(beforeCount + 1));
	});

	it("renders selected book chip and adds another book via BookPicker menu", async () => {
		lorebook.books = [
			{ id: "b-1", name: "세계관 A", description: "", createdAt: 1700000000, updatedAt: 1700000000 },
			{ id: "b-2", name: "세계관 B", description: "", createdAt: 1700000000, updatedAt: 1700000000 },
		];
		lorebook.loaded = true;
		const onchange = vi.fn();

		render(BookPicker, { props: { value: ["b-1"], onchange, label: "로어북" } });

		expect(screen.getByRole("button", { name: "세계관 A" })).toBeInTheDocument();
		await fireEvent.click(screen.getByRole("button", { name: "로어북에 로어북 넣기" }));
		await fireEvent.click(await screen.findByRole("menuitem", { name: "세계관 B" }));
		expect(onchange).toHaveBeenCalledWith(["b-1", "b-2"]);
	});
});
