import { cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/svelte";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { createMockTransport } from "$/lib/ipc/mockTransport";
import App from "$/app/App.svelte";
import { toasts } from "$/ui/notices.svelte";
import { drawCard } from "./card";

vi.mock("./card", async importOriginal => ({
	...await importOriginal<typeof import("./card")>(),
	drawCard: vi.fn(async () => ({ toDataURL: () => "data:image/png;base64,QQ==" })),
}));

const decode = Object.getOwnPropertyDescriptor(HTMLImageElement.prototype, "decode");
beforeEach(() => {
	history.replaceState(null, "", "#/story/story-root");
	localStorage.clear();
	vi.clearAllMocks();
	vi.stubGlobal("URL", class extends URL {
		static createObjectURL = () => "blob:card-fixture";
		static revokeObjectURL = () => {};
	});
	Object.defineProperty(HTMLImageElement.prototype, "decode", { configurable: true, value: vi.fn(async () => {}) });
});
afterEach(() => {
	cleanup();
	toasts.length = 0;
	vi.unstubAllGlobals();
	vi.restoreAllMocks();
	if (decode) Object.defineProperty(HTMLImageElement.prototype, "decode", decode);
	else Reflect.deleteProperty(HTMLImageElement.prototype, "decode");
});

describe("이미지 카드 배경", () => {
	it("카드를 열 때 에셋을 읽지 않고, 고르기를 누른 뒤 썸네일만 읽으며 선택한 원본으로 미리 보기를 그린다", async () => {
		const transport = createMockTransport();
		await transport.commands.storyAddCastMemberV1("story-root", "person-yuna");
		const ids = ["card-asset-1", "card-asset-2", "card-asset-3"];
		const people = transport.commands.storyListPeopleV1.bind(transport.commands);
		vi.spyOn(transport.commands, "storyListPeopleV1").mockImplementation(async deleted =>
			(await people(deleted)).map(person => person.id !== "person-yuna" ? person : {
				...person,
				metaJson: JSON.stringify({ ...JSON.parse(person.metaJson), assets: { expressions: Object.fromEntries(ids.map(id => [id, id])) } }),
			}));
		const thumb = vi.spyOn(transport.commands, "blobThumbnailV1").mockImplementation(async ({ sha256 }) => ({ sha256, mimeType: "image/jpeg", byteLen: 1, dataB64: "QQ==" }));
		const get = vi.spyOn(transport.commands, "blobGetV1").mockImplementation(async ({ sha256 }) => ({ sha256, mimeType: "image/png", byteLen: 1, dataB64: "QQ==" }));
		const reads = (calls: typeof get.mock.calls) => calls.map(([input]) => input.sha256).filter(sha => ids.includes(sha));
		render(App, { transport });
		await screen.findByRole("navigation", { name: "화면" }, { timeout: 15000 });
		const main = within(await screen.findByRole("main"));
		await main.findByText(/meet at the bookstore/, {}, { timeout: 15000 });
		await fireEvent.click(await main.findByRole("button", { name: "Me 메시지 메뉴" }));
		await fireEvent.click(await main.findByRole("menuitem", { name: "이미지 카드" }));
		const dialog = within(await screen.findByRole("dialog", { name: "이미지 카드" }));
		await waitFor(() => expect(drawCard).toHaveBeenCalled());
		expect(reads(get.mock.calls)).toEqual([]);
		expect(reads(thumb.mock.calls)).toEqual([]);

		const choose = dialog.getByRole("button", { name: "배경 이미지 고르기" });
		expect(choose).toHaveAttribute("aria-expanded", "false");
		await fireEvent.click(choose);
		expect(choose).toHaveAttribute("aria-expanded", "true");
		await waitFor(() => expect(reads(thumb.mock.calls)).toEqual(ids));
		expect(reads(get.mock.calls)).toEqual([]);
		const choices = dialog.getAllByRole("radio", { name: /배경 이미지 [0-9]+/ });
		await fireEvent.click(choices[1]);
		await waitFor(() => expect(reads(get.mock.calls)).toEqual([ids[1]]));
		await waitFor(() => expect(vi.mocked(drawCard).mock.calls.at(-1)?.[0].picture).toBeInstanceOf(HTMLImageElement));
		expect(choose).toHaveAttribute("aria-expanded", "false");
		await waitFor(() => expect(choose.querySelector("img")).not.toBeNull());
	}, 30000);
});
