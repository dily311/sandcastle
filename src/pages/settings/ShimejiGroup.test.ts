import { cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/svelte";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import App from "$/app/App.svelte";
import { createMockTransport } from "$/lib/ipc/mockTransport";
import type { TaskTransport } from "$/lib/ipc/transport";
import { toasts } from "$/ui/notices.svelte";
import { setNarrow } from "../../../vitest.setup";

function desktop(): TaskTransport {
	return {
		...createMockTransport(),
		window: {
			framed: async () => true, maximized: async () => false,
			close: async () => {}, minimize: async () => {}, toggleMaximize: async () => {},
			onResized: async () => () => {},
		},
	};
}

beforeEach(() => {
	history.replaceState(null, "", "#/settings/theme");
	localStorage.clear();
	setNarrow(false);
	vi.spyOn(navigator, "userAgent", "get").mockReturnValue("Windows NT 10.0");
});
afterEach(() => { cleanup(); vi.restoreAllMocks(); toasts.length = 0; });

describe("desktop companion from the main settings route", () => {
	it("creates and starts standalone friends with no character link or visible decode budget", async () => {
		const transport = desktop();
		const api = transport.commands;
		const asset = { source: "managedFile" as const, sha256: "a".repeat(64), ext: "png" };
		vi.spyOn(api, "shimejiImportAssetV1").mockResolvedValue({ asset, frames: 1, decodedBytes: 1024, mimeType: "image/png", dataB64: "AAAA" });
		render(App, { transport });
		await screen.findByText("시스템 테마", {}, { timeout: 10000 });
		await fireEvent.click(await screen.findByRole("link", { name: "데스크톱 친구" }));
		const add = await screen.findByRole("button", { name: "친구 추가" });
		expect(screen.queryByRole("heading", { level: 3, name: "데스크톱 친구" })).toBeNull();
		await waitFor(() => expect(add).toBeEnabled());
		await fireEvent.click(add);
		await waitFor(async () => expect(await api.shimejiSettingsGetV1()).toHaveLength(1));
		expect((await api.shimejiSettingsGetV1())[0].settings.characterId).toBe("");
		const start = await screen.findByRole("button", { name: "켜기" });
		expect(start).toBeDisabled();
		expect(screen.queryByText(/디코딩 용량/)).toBeNull();
		vi.spyOn(HTMLInputElement.prototype, "click").mockImplementationOnce(function (this: HTMLInputElement) {
			Object.defineProperty(this, "files", { value: [new File(["synthetic"], "still.png", { type: "image/png" })] });
			this.dispatchEvent(new Event("change"));
		});
		await fireEvent.click(screen.getByRole("button", { name: "정지 그림 · 그림 선택" }));
		await waitFor(() => expect(start).toBeEnabled());
		const listStart = screen.getByRole("button", { name: "데스크톱 친구 1 켜기" });
		expect(listStart).toBeEnabled();
		await fireEvent.click(listStart);
		await waitFor(async () => expect(await api.shimejiSettingsGetV1()).toMatchObject([{ slot: 0, settings: { enabled: true, characterId: "", sprites: { still: asset } } }]));
		await waitFor(() => expect(add).toBeEnabled());
		await fireEvent.click(add);
		await waitFor(async () => expect((await api.shimejiSettingsGetV1()).map(f => f.settings.characterId)).toEqual(["", ""]));
	}, 30000);

	async function runningFriend() {
		const transport = desktop();
		const api = transport.commands;
		const [friend] = await api.shimejiFriendAddV1("");
		const image = (id: string) => ({
			asset: { source: "managedFile" as const, sha256: id.repeat(64), ext: "png" },
			frames: 1, decodedBytes: 1024, mimeType: "image/png", dataB64: id.repeat(4),
		});
		const original = image("a");
		await api.shimejiSettingsSetV1(0, { ...friend.settings, enabled: true, sprites: { ...friend.settings.sprites, still: original.asset } });
		vi.spyOn(api, "shimejiFriendAssetV1").mockResolvedValue(original);
		const save = vi.spyOn(api, "shimejiSettingsSetV1");
		const upload = vi.spyOn(api, "shimejiImportAssetV1").mockResolvedValueOnce(image("b")).mockResolvedValueOnce(image("c"));
		render(App, { transport });
		await screen.findByText("시스템 테마", {}, { timeout: 10000 });
		await fireEvent.click(await screen.findByRole("link", { name: "데스크톱 친구" }));
		await fireEvent.click(await screen.findByRole("button", { name: "데스크톱 친구 1 편집" }));
		const pick = await screen.findByRole("button", { name: "정지 그림 · 그림 선택" });
		await waitFor(() => expect(pick).toBeEnabled());
		return { api, save, upload, image, pick };
	}

	it("stops with saved art while keeping unsaved edits in the disabled editor", async () => {
		const { api, save } = await runningFriend();
		const [saved] = await api.shimejiSettingsGetV1();
		const still = within(screen.getByRole("group", { name: "정지 그림" }));
		await fireEvent.click(still.getByRole("button", { name: "제거" }));
		await fireEvent.click(screen.getByRole("switch", { name: "클릭 통과" }));
		await fireEvent.click(screen.getByRole("button", { name: "데스크톱 친구 1 끄기" }));
		expect(await screen.findByRole("button", { name: "켜기" })).toBeDisabled();
		const stopped = { ...saved.settings, enabled: false };
		expect(save).toHaveBeenCalledWith(saved.slot, stopped);
		expect(await api.shimejiSettingsGetV1()).toEqual([{ ...saved, settings: stopped }]);
		expect(still.queryByRole("button", { name: "제거" })).toBeNull();
		expect(screen.getByRole("switch", { name: "클릭 통과" })).toBeChecked();
	}, 20000);

	it("immediately applies a picked replacement to a running friend", async () => {
		const { api, save, image, pick } = await runningFriend();
		vi.spyOn(HTMLInputElement.prototype, "click").mockImplementationOnce(function (this: HTMLInputElement) {
			Object.defineProperty(this, "files", { value: [new File(["new"], "new.png")] });
			this.dispatchEvent(new Event("change"));
		});
		await fireEvent.click(pick);
		await waitFor(() => expect(save).toHaveBeenCalledOnce());
		expect(await api.shimejiSettingsGetV1()).toMatchObject([{ settings: { enabled: true, sprites: { still: image("b").asset } } }]);
	}, 20000);

	it("imports dropped frames once, then reorders them without triggering another upload", async () => {
		const { api, save, upload, image } = await runningFriend();
		const target = screen.getByRole("group", { name: "걷기" });
		const drop = { dataTransfer: { types: ["Files"], files: [new File(["1"], "1.png"), new File(["2"], "2.png")] } };
		await fireEvent.dragOver(target, drop);
		await fireEvent.drop(target, drop);
		await waitFor(() => expect(save).toHaveBeenCalledOnce());
		const order = async () => (await api.shimejiSettingsGetV1())[0].settings.sprites.walk.frames.map(f => f.asset);
		expect(await order()).toEqual([image("b").asset, image("c").asset]);
		const first = screen.getByRole("group", { name: "걷기 1" });
		const second = screen.getByRole("group", { name: "걷기 2" });
		await fireEvent.dragStart(first);
		await fireEvent.dragOver(second, drop);
		await fireEvent.drop(second, drop);
		await fireEvent.dragEnd(first);
		await fireEvent.click(screen.getByRole("button", { name: "변경 적용" }));
		await waitFor(async () => expect(await order()).toEqual([image("c").asset, image("b").asset]));
		expect(upload).toHaveBeenCalledTimes(2);
	}, 20000);

	it("keeps saved art and the dropped draft separate after a failed live update", async () => {
		const { api, save, image, pick } = await runningFriend();
		save.mockRejectedValueOnce({ code: "SHIMEJI_INVALID_ASSET" });
		await fireEvent.drop(pick, { dataTransfer: { types: ["Files"], files: [new File(["new"], "still.png")] } });
		await waitFor(() => expect(toasts.some(t => t.text.includes("변경을 적용하지 못했어요"))).toBe(true));
		const still = async () => (await api.shimejiSettingsGetV1())[0].settings.sprites.still;
		expect(await still()).toEqual(image("a").asset);
		expect(screen.getByRole("img", { name: "정지 그림" })).toHaveAttribute("src", "data:image/png;base64,bbbb");
		await fireEvent.click(screen.getByRole("button", { name: "변경 적용" }));
		await waitFor(async () => expect(await still()).toEqual(image("b").asset));
	}, 20000);

	it("adds two independent friends, enables both and addresses individual recovery and removal", async () => {
		const transport = desktop();
		const api = transport.commands;
		const restore = vi.spyOn(api, "shimejiRecoverControlsV1");
		const primary = vi.spyOn(api, "shimejiBringToPrimaryV1");
		const save = vi.spyOn(api, "shimejiSettingsSetV1");
		const decode = vi.spyOn(api, "shimejiFriendAssetV1");
		const remove = vi.spyOn(api, "shimejiFriendRemoveV1");
		const add = vi.spyOn(api, "shimejiFriendAddV1");
		const mina = await api.storyCreatePersonV1({ name: "Mina", kind: "character", metaJson: JSON.stringify({ assets: { avatarBlobSha256: "a".repeat(64) } }) });
		const nora = await api.storyCreatePersonV1({ name: "Nora", kind: "character", metaJson: JSON.stringify({ assets: { avatarBlobSha256: "b".repeat(64) } }) });
		vi.spyOn(api, "shimejiInspectBlobV1").mockImplementation(async sha256 => ({ asset: { source: "blobRef", sha256 }, frames: 1, decodedBytes: 1024, mimeType: "image/png", dataB64: "AAAA" }));
		render(App, { transport });
		await screen.findByText("시스템 테마", {}, { timeout: 10000 });
		expect(screen.queryByRole("button", { name: "친구 추가" })).toBeNull();
		await fireEvent.click(await screen.findByRole("link", { name: "데스크톱 친구" }));
		expect(location.hash).toBe("#/settings/shimeji");
		const button = await screen.findByRole("button", { name: "친구 추가" });
		await waitFor(() => expect(button).toBeEnabled());
		expect(save).not.toHaveBeenCalled();
		expect(decode).not.toHaveBeenCalled();
		async function addAndShow(person: { id: string }, hash: string) {
			await fireEvent.click(button);
			const link = await screen.findByRole("combobox", { name: "캐릭터 연결 (선택)" });
			await waitFor(() => expect(link).toBeEnabled());
			await fireEvent.change(link, { target: { value: person.id } });
			const start = await screen.findByRole("button", { name: "켜기" });
			expect(start).toBeDisabled();
			const art = screen.getByRole("combobox", { name: /정지 그림 · 캐릭터 그림 사용/ });
			await waitFor(() => expect(art).toBeEnabled());
			await fireEvent.change(art, { target: { value: hash } });
			await waitFor(() => expect(start).toBeEnabled());
			await fireEvent.click(start);
			await waitFor(async () => expect((await api.shimejiSettingsGetV1()).find(f => f.settings.characterId === person.id)?.settings.enabled).toBe(true));
			await waitFor(() => expect(button).toBeEnabled());
		}
		await addAndShow(mina, "a".repeat(64));
		await addAndShow(nora, "b".repeat(64));
		expect(add.mock.calls.map(call => call[0])).toEqual(["", ""]);
		expect(await api.shimejiSettingsGetV1()).toMatchObject([
			{ slot: 0, settings: { characterId: mina.id, enabled: true, sprites: { still: { source: "blobRef", sha256: "a".repeat(64) } } } },
			{ slot: 1, settings: { characterId: nora.id, enabled: true, sprites: { still: { source: "blobRef", sha256: "b".repeat(64) } } } },
		]);
		await fireEvent.click(await screen.findByRole("button", { name: "Nora 메뉴" }));
		await fireEvent.click(await screen.findByRole("menuitem", { name: "조작 복구" }));
		await waitFor(() => expect(restore).toHaveBeenCalledWith(1));
		await waitFor(() => expect(screen.getByRole("button", { name: "Nora 편집" })).toBeEnabled());
		await fireEvent.click(screen.getByRole("button", { name: "Nora 메뉴" }));
		await fireEvent.click(await screen.findByRole("menuitem", { name: "주 화면으로 가져오기" }));
		await waitFor(() => expect(primary).toHaveBeenCalledWith(1));
		await waitFor(() => expect(screen.getByRole("button", { name: "Mina 끄기" })).toBeEnabled());
		await fireEvent.click(screen.getByRole("button", { name: "Mina 끄기" }));
		await waitFor(async () => expect((await api.shimejiSettingsGetV1()).map(f => f.settings.enabled)).toEqual([false, true]));
		await waitFor(() => expect(screen.getByRole("button", { name: "Nora 편집" })).toBeEnabled());
		await fireEvent.click(screen.getByRole("button", { name: "Nora 메뉴" }));
		await fireEvent.click(await screen.findByRole("menuitem", { name: "제거" }));
		const dialog = within(await screen.findByRole("dialog", { name: /Nora.*데스크톱 친구에서 제거/ }));
		await fireEvent.click(dialog.getByRole("button", { name: "취소" }));
		expect(remove).not.toHaveBeenCalled();
		await fireEvent.click(screen.getByRole("button", { name: "Nora 메뉴" }));
		await fireEvent.click(await screen.findByRole("menuitem", { name: "제거" }));
		await fireEvent.click(within(await screen.findByRole("dialog", { name: /Nora.*데스크톱 친구에서 제거/ })).getByRole("button", { name: "제거" }));
		await waitFor(() => expect(remove).toHaveBeenCalledWith(1));
		expect((await api.shimejiSettingsGetV1()).map(f => f.settings.characterId)).toEqual([mina.id]);
		expect((await api.storyListPeopleV1(false)).some(p => p.id === nora.id)).toBe(true);
	}, 30000);


	it("preserves migrated artwork and allows optional association and unlinking", async () => {
		const transport = desktop();
		const api = transport.commands;
		const person = await api.storyCreatePersonV1({ name: "Mina", kind: "character" });
		// Seed the synthetic migrated profile, not a production Add invocation.
		const [draft] = await api.shimejiFriendAddV1("");
		const asset = { source: "blobRef" as const, sha256: "a".repeat(64) };
		await api.shimejiSettingsSetV1(draft.slot, { ...draft.settings, scale: 1.25, sprites: { ...draft.settings.sprites, still: asset } });
		vi.spyOn(api, "shimejiFriendAssetV1").mockResolvedValue({ asset, frames: 1, decodedBytes: 1024, mimeType: "image/png", dataB64: "AAAA" });
		render(App, { transport });
		await screen.findByText("시스템 테마", {}, { timeout: 10000 });
		await fireEvent.click(await screen.findByRole("link", { name: "데스크톱 친구" }));
		const edit = await screen.findByRole("button", { name: /\uD3B8\uC9D1$/ });
		await waitFor(() => expect(edit).toBeEnabled());
		await fireEvent.click(edit);
		const character = await screen.findByRole("combobox", { name: "캐릭터 연결 (선택)" });
		await waitFor(() => expect(character).toBeEnabled());
		await fireEvent.change(character, { target: { value: person.id } });
		const start = await screen.findByRole("button", { name: "\uCF1C\uAE30" });
		await waitFor(() => expect(start).toBeEnabled());
		await fireEvent.click(start);
		await waitFor(async () => expect(await api.shimejiSettingsGetV1()).toMatchObject([{ slot: 0, settings: { characterId: person.id, enabled: true, scale: 1.25, sprites: { still: asset } } }]));
		await waitFor(() => expect(screen.getByRole("combobox", { name: "캐릭터 연결 (선택)" })).toBeEnabled());
		await fireEvent.change(screen.getByRole("combobox", { name: "캐릭터 연결 (선택)" }), { target: { value: "" } });
		await fireEvent.click(screen.getByRole("button", { name: "변경 적용" }));
		await waitFor(async () => expect(await api.shimejiSettingsGetV1()).toMatchObject([{ slot: 0, settings: { characterId: "", enabled: true, scale: 1.25, sprites: { still: asset } } }]));
	}, 20000);

	it("bounds friend slots and rejects duplicate character bindings without replacing existing entries", async () => {
		const api = desktop().commands;
		for (let i = 0; i < 4; i++) await api.shimejiFriendAddV1(`character-${i}`);
		await expect(api.shimejiFriendAddV1("character-0")).rejects.toMatchObject({ code: "SHIMEJI_DUPLICATE_FRIEND" });
		await expect(api.shimejiFriendAddV1("character-4")).rejects.toMatchObject({ code: "SHIMEJI_FRIEND_LIMIT" });
		const original = await api.shimejiSettingsGetV1();
		await expect(api.shimejiSettingsSetV1(0, { ...original[0].settings, characterId: "character-1" })).rejects.toMatchObject({ code: "SHIMEJI_DUPLICATE_FRIEND" });
		expect(await api.shimejiSettingsGetV1()).toEqual(original);
	});

		it("rechecks multiple unread rooms when one is chosen and ignores unrelated OS notifications", async () => {
		const transport = desktop();
		let open!: Parameters<NonNullable<TaskTransport["onOpen"]>>[0];
		transport.onOpen = async cb => { open = cb; return () => {}; };
		const resolve = vi.spyOn(transport.commands, "shimejiEnvelopeOpenV1").mockResolvedValueOnce([
			{ storyId: "first", channel: "dm:a" }, { storyId: "second", channel: "dm:b" },
		]).mockResolvedValue([]);
		render(App, { transport });
		await screen.findByText("시스템 테마", {}, { timeout: 10000 });
		open({ storyId: null, channel: null });
		expect(resolve).not.toHaveBeenCalled();
		open({ storyId: null, channel: "shimeji:open:1:character-nora" });
		await fireEvent.click(await screen.findByRole("button", { name: /^1 ·/ }));
		await waitFor(() => expect(resolve).toHaveBeenCalledTimes(2));
		expect(resolve.mock.calls).toEqual([[1, "character-nora"], [1, "character-nora"]]);
		expect(location.hash).toBe("#/settings/theme");
	}, 20000);

	it.each(["Android", "remote"])("does not load device settings for %s", async mode => {
		const transport = desktop();
		if (mode === "remote") transport.remote = true;
		else vi.spyOn(navigator, "userAgent", "get").mockReturnValue("Android");
		const get = vi.spyOn(transport.commands, "shimejiSettingsGetV1");
		render(App, { transport });
		await screen.findByText("시스템 테마", {}, { timeout: 10000 });
		expect(screen.queryByRole("link", { name: "데스크톱 친구" })).toBeNull();
		location.hash = "#/settings/shimeji";
		await screen.findByRole("heading", { name: "일반", level: 2 });
		expect(screen.queryByRole("button", { name: "조작 복구" })).toBeNull();
		expect(get).not.toHaveBeenCalled();
	}, 20000);
});
