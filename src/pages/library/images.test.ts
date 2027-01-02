import { cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/svelte";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import App from "$/app/App.svelte";
import { createMockTransport } from "$/lib/ipc/mockTransport";
import { toasts } from "$/ui/notices.svelte";
import { setNarrow } from "../../../vitest.setup";

beforeEach(() => {
	history.replaceState(null, "", "#/library");
	localStorage.clear();
	setNarrow(false);
});
afterEach(() => {
	cleanup();
	toasts.length = 0;
	vi.restoreAllMocks();
});

const openImages = async (transport: ReturnType<typeof createMockTransport>) => {
	render(App, { transport });
	await fireEvent.click(await screen.findByRole("tab", { name: "이미지" }, { timeout: 15000 }));
	return within(await screen.findByRole("list", { name: "이미지" }));
};

describe("image library", () => {
	it("keeps a trashed character folder until purge and preserves a shared portrait", async () => {
		const transport = createMockTransport();
		const api = transport.commands;
		const put = async (name: string) => (await api.blobPutV1({ mimeType: "image/png", dataB64: btoa(name) })).sha256;
		const shared = await put("shared");
		const own = await put("own");
		for (const targetId of ["person-me", "person-yuna"]) {
			await api.personSetAssetsV1({ targetId, avatarBlobSha256: shared, backgroundBlobSha256: targetId === "person-yuna" ? own : null, expressions: [] });
		}
		await api.storySoftDeleteV1("person", ["person-yuna"], null, null);
		const images = await api.blobListImagesV1();
		expect(images.find(i => i.sha256 === shared)?.inTrash).toBe(false);
		expect(images.find(i => i.sha256 === own)?.inTrash).toBe(true);
		const root = await openImages(transport);
		await fireEvent.click(root.getByRole("button", { name: /^캐릭터/ }));
		await fireEvent.click(await screen.findByRole("button", { name: /Yuna.*휴지통에 있음/ }));
		expect(screen.getAllByText("휴지통에 있음")).toHaveLength(1);
		expect(within(screen.getByRole("list", { name: "Yuna" })).getAllByRole("listitem")).toHaveLength(2);
		await api.trashPurgeV1({ scope: "all" }, null, null);
		const remaining = (await api.blobListImagesV1()).map(i => i.sha256);
		expect(remaining).toContain(shared);
		expect(remaining).not.toContain(own);
	}, 30000);

	it("groups individual persona and character folders under separate categories and keeps the existing people filter", async () => {
		const transport = createMockTransport();
		for (const id of ["person-me", "person-yuna"]) {
			const { sha256 } = await transport.commands.blobPutV1({ mimeType: "image/png", dataB64: btoa(id) });
			await transport.commands.personSetAssetsV1({ targetId: id, avatarBlobSha256: sha256, backgroundBlobSha256: null, expressions: [] });
		}
		const root = await openImages(transport);
		expect(root.getByRole("button", { name: /^페르소나/ })).toBeInTheDocument();
		expect(root.getByRole("button", { name: /^캐릭터/ })).toBeInTheDocument();
		expect(root.queryByRole("button", { name: /^Yuna/ })).toBeNull();

		await fireEvent.click(root.getByRole("button", { name: /^캐릭터/ }));
		const characters = within(await screen.findByRole("list", { name: "캐릭터" }));
		expect(characters.getByRole("button", { name: /^Yuna/ })).toBeInTheDocument();
		expect(characters.queryByRole("button", { name: /^Me/ })).toBeNull();
		await fireEvent.click(characters.getByRole("button", { name: /^Yuna/ }));
		expect(within(await screen.findByRole("list", { name: "Yuna" })).getAllByRole("listitem")).toHaveLength(1);
		await fireEvent.click(screen.getByRole("button", { name: "폴더 목록으로" }));
		expect(await screen.findByRole("list", { name: "캐릭터" })).toBeInTheDocument();
		await fireEvent.click(screen.getByRole("button", { name: "폴더 목록으로" }));

		await fireEvent.click(screen.getByRole("button", { name: "필터와 정렬" }));
		await fireEvent.click(within(screen.getByRole("dialog", { name: "필터와 정렬" })).getByRole("button", { name: /^필터/ }));
		await fireEvent.click(screen.getByRole("radio", { name: "인물" }));
		const filtered = within(await screen.findByRole("list", { name: "이미지" }));
		await waitFor(() => expect(filtered.getAllByRole("listitem")).toHaveLength(2));
		await fireEvent.click(screen.getByRole("button", { name: "필터와 정렬" }));
		await fireEvent.click(filtered.getByRole("button", { name: /^페르소나/ }));
		const personas = within(await screen.findByRole("list", { name: "페르소나" }));
		expect(personas.getByRole("button", { name: /^Me/ })).toBeInTheDocument();
		expect(personas.queryByRole("button", { name: /^Yuna/ })).toBeNull();
	}, 30000);

	it("uploads selected images through the existing picture API and refreshes the unassigned pictures folder", async () => {
		const transport = createMockTransport();
		const before = await transport.commands.blobListImagesV1();
		const put = vi.spyOn(transport.commands, "blobPutV1");
		await openImages(transport);
		vi.spyOn(HTMLInputElement.prototype, "click").mockImplementationOnce(function (this: HTMLInputElement) {
			expect(this.accept).toBe("image/*");
			expect(this.multiple).toBe(true);
			Object.defineProperty(this, "files", { value: [
				new File(["GIF89atest1"], "one.gif", { type: "image/gif" }),
				new File(["GIF89atest2"], "two.gif", { type: "image/gif" }),
			] });
			this.dispatchEvent(new Event("change"));
		});
		await fireEvent.click(screen.getByRole("button", { name: "이미지 올리기" }));
		const rest = within(await screen.findByRole("list", { name: "대화와 기타" }));
		await waitFor(() => expect(put).toHaveBeenCalledTimes(2));
		for (const [input] of put.mock.calls) expect(input).toMatchObject({ mimeType: "image/gif", scope: { kind: "global" } });
		expect(await transport.commands.blobListImagesV1()).toHaveLength(before.length + 2);
		expect(rest.getAllByRole("listitem")).toHaveLength(before.length + 2);
	}, 30000);
});

it("a registered Vibe is a library item image, and deleting it removes only that image reference", async () => {
	const transport = createMockTransport();
	const { sha256 } = await transport.commands.blobPutV1({ mimeType: "image/png", dataB64: btoa("synthetic vibe") });
	const metadata = [{ key: "prompt", text: "exact prompt" }];
	const style = await transport.commands.libraryUpsertV1({
		kind: "document", name: "Synthetic style", scope: "global", enabled: true, sortOrder: 0,
		dataJson: JSON.stringify({ text: "keep style", imageStyle: { negative: "keep", pictures: [], metadata, vibePicture: sha256 } })
	});
	const root = await openImages(transport);
	await fireEvent.click(root.getByRole("button", { name: /^Synthetic style/ }));
	const folder = within(await screen.findByRole("list", { name: "Synthetic style" }));
	await fireEvent.click(folder.getByRole("button", { name: /Synthetic style · Vibe Transfer/ }));
	const viewer = within(await screen.findByRole("dialog", { name: /Synthetic style/ }));
	await fireEvent.click(viewer.getByRole("button", { name: "이미지 메뉴" }));
	await fireEvent.click(await screen.findByRole("menuitem", { name: "삭제" }));
	await fireEvent.click(within(await screen.findByRole("dialog", { name: "이미지를 삭제할까요?" })).getByRole("button", { name: "삭제" }));
	await waitFor(async () => expect((await transport.commands.blobListImagesV1()).map(b => b.sha256)).not.toContain(sha256));
	const updated = (await transport.commands.libraryListV1("document", false)).find(item => item.id === style.id)!;
	expect(JSON.parse(updated.dataJson)).toEqual({ text: "keep style", imageStyle: { negative: "keep", pictures: [], metadata } });
}, 30000);