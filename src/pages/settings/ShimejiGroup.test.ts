import { cleanup, fireEvent, render, screen, waitFor } from "@testing-library/svelte";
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
	it("starts off, requires art and restores controls without opening the editor", async () => {
		const transport = desktop();
		const api = transport.commands;
		const restore = vi.spyOn(api, "shimejiRecoverControlsV1");
		const primary = vi.spyOn(api, "shimejiBringToPrimaryV1");
		const save = vi.spyOn(api, "shimejiSettingsSetV1");
		const decode = vi.spyOn(api, "shimejiWidgetAssetV1");
		const person = await api.storyCreatePersonV1({ name: "Mina", kind: "character", metaJson: JSON.stringify({ assets: { avatarBlobSha256: "a".repeat(64) } }) });
		vi.spyOn(api, "shimejiInspectBlobV1").mockImplementation(async sha256 => ({ asset: { source: "blobRef", sha256 }, frames: 1, decodedBytes: 1024, mimeType: "image/png", dataB64: "AAAA" }));
		render(App, { transport });
		await screen.findByText("시스템 테마", {}, { timeout: 10000 });
		expect(screen.queryByRole("button", { name: "조작 복구" })).toBeNull();
		const link = await screen.findByRole("link", { name: "데스크톱 친구" });
		await fireEvent.click(link);
		expect(location.hash).toBe("#/settings/shimeji");
		const recover = await screen.findByRole("button", { name: "조작 복구" }, { timeout: 10000 });
		await waitFor(() => expect(recover).toBeEnabled());
		expect(save).not.toHaveBeenCalled();
		expect(decode).not.toHaveBeenCalled();
		await fireEvent.click(recover);
		expect(restore).toHaveBeenCalledOnce();
		await waitFor(() => expect(recover).toBeEnabled());
		await fireEvent.click(screen.getByRole("button", { name: "주 화면으로 가져오기" }));
		expect(primary).toHaveBeenCalledOnce();
		await waitFor(() => expect(recover).toBeEnabled());
		await fireEvent.click(screen.getByRole("button", { name: /데스크톱 친구/ }));
		const start = screen.getByRole("button", { name: "켜기" });
		expect(start).toBeDisabled();
		await fireEvent.change(screen.getByRole("combobox", { name: "캐릭터" }), { target: { value: person.id } });
		await fireEvent.change(screen.getByRole("combobox", { name: /정지 그림 · 캐릭터 그림 사용/ }), { target: { value: "a".repeat(64) } });
		await waitFor(() => expect(start).toBeEnabled());
		await fireEvent.click(start);
		await waitFor(() => expect(save).toHaveBeenCalledWith(expect.objectContaining({ characterId: person.id, enabled: true })));
		await fireEvent.click(await screen.findByRole("button", { name: "끄기" }));
		await waitFor(() => expect(save).toHaveBeenLastCalledWith(expect.objectContaining({ enabled: false })));
	}, 30000);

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
		open({ storyId: null, channel: "shimeji:open" });
		await fireEvent.click(await screen.findByRole("button", { name: /^1 ·/ }));
		await waitFor(() => expect(resolve).toHaveBeenCalledTimes(2));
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
