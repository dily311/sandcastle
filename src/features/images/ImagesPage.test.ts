import { fireEvent, render, screen, waitFor } from "@testing-library/svelte";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import "$/lib/utils/i18n";
import { library } from "$/features/character/library.svelte";
import type { GeneratedImage_Serialize } from "$/ipc/bindings";
import { installInvokeMock, type MockInvokeController } from "$shared/ipc/mock";
import { toasts } from "$shared/stores/toast.svelte";
import ImageLibraryDialog from "$shared/ui/ImageLibraryDialog.svelte";
import ImagesPage from "./ImagesPage.svelte";

function makeImage(overrides: Partial<GeneratedImage_Serialize> = {}): GeneratedImage_Serialize {
	return {
		path: "C:\\images\\cabin.png",
		source: "upload",
		messageId: null,
		conversationId: null,
		createdAt: 1700000000,
		meta: [],
		album: null,
		name: "숲속의 오두막",
		description: null,
		tags: ["upload"],
		readonly: false,
		folder: "배경",
		...overrides,
	};
}

describe("ImagesPage & ImageLibraryDialog", () => {
	let mock: MockInvokeController | null = null;

	beforeEach(() => {
		library.loaded = false;
		library.characters = [];
		library.personas = [];
		library.stories = [];
		toasts.items = [];
	});

	afterEach(() => {
		mock?.restore();
		mock = null;
		toasts.items = [];
	});

	it("renders saved images and omits image generation controls", async () => {
		const imgs = [
			makeImage({ path: "C:\\images\\cabin.png", name: "숲속의 오두막", folder: "배경" }),
			makeImage({ path: "C:\\images\\stars.png", name: "밤하늘 별빛", folder: null }),
		];

		mock = installInvokeMock((cmd) => {
			switch (cmd) {
				case "list_all_images":
					return imgs;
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

		render(ImagesPage);

		// Switch from folder view to flat view to inspect all saved images
		await waitFor(() => expect(screen.getByRole("button", { name: /^전체/ })).toBeInTheDocument());
		await fireEvent.click(screen.getByRole("button", { name: /^전체/ }));

		await waitFor(() => expect(screen.getByText("숲속의 오두막")).toBeInTheDocument());
		expect(screen.getByText("밤하늘 별빛")).toBeInTheDocument();
		expect(screen.queryByRole("button", { name: /이미지 생성/ })).not.toBeInTheDocument();
	});

	it("lets the user pick a saved image from ImageLibraryDialog", async () => {
		const imgs = [
			makeImage({ path: "C:\\images\\avatar.png", name: "대표 프로필", source: "upload", folder: null }),
		];

		mock = installInvokeMock((cmd) => {
			if (cmd === "list_all_images") return imgs;
			return [];
		});

		const onpick = vi.fn();
		const onclose = vi.fn();
		render(ImageLibraryDialog, { props: { open: true, value: null, onpick, onclose } });

		// Switch modal to flat view and pick the saved image
		await waitFor(() => expect(screen.getByRole("button", { name: /^전체/ })).toBeInTheDocument());
		await fireEvent.click(screen.getByRole("button", { name: /^전체/ }));
		await waitFor(() => expect(screen.getByText("대표 프로필")).toBeInTheDocument());
		await fireEvent.click(screen.getByRole("button", { name: /대표 프로필/ }));

		expect(onpick).toHaveBeenCalledWith("C:\\images\\avatar.png");
		expect(onclose).toHaveBeenCalled();
	});
});
