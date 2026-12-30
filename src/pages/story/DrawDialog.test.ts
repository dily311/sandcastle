import { cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/svelte";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import App from "$/app/App.svelte";
import { createMockTransport } from "$/lib/ipc/mockTransport";
import { toasts } from "$/ui/notices.svelte";
import { setNarrow } from "../../../vitest.setup";

beforeEach(() => {
	history.replaceState(null, "", "#/story/story-root");
	localStorage.clear();
	setNarrow(false);
});

afterEach(() => {
	cleanup();
	toasts.length = 0;
	vi.restoreAllMocks();
});

describe("DrawDialog 안정적 requestId 전달", () => {
	it("같은 제출 재시도에는 동일한 requestId를 재사용하고 프롬프트 변경 시 새 requestId를 발급한다", async () => {
		const transport = createMockTransport();
		const { media } = await transport.commands.appSettingsGetV1();
		await transport.commands.storyAddCastMemberV1("story-root", "person-yuna");
		await transport.commands.appSettingsSetV1({
			media: { ...media, image: { ...media.image, enabled: true, profileId: "p" } },
		});

		const generateSpy = vi
			.spyOn(transport.commands, "imageGenerateV1")
			.mockRejectedValueOnce({ code: "PROVIDER_UNREACHABLE", message: "temp network error", retryable: true })
			.mockRejectedValueOnce({ code: "PROVIDER_UNREACHABLE", message: "temp network error", retryable: true })
			.mockResolvedValueOnce({ blobSha256: "b".repeat(64), mimeType: "image/png", byteLen: 12, seed: 7, eventSeq: "99" });

		render(App, { transport });
		await screen.findByRole("navigation", { name: "화면" }, { timeout: 10000 });
		const main = within(screen.getByRole("main"));
		await fireEvent.click(await main.findByRole("button", { name: "Me 메시지 메뉴" }, { timeout: 10000 }));
		await fireEvent.click(await main.findByRole("menuitem", { name: "장면 그리기" }));

		const dialog = within(await screen.findByRole("dialog", { name: "장면 그리기" }));
		const textbox = dialog.getByRole("textbox");
		await fireEvent.input(textbox, { target: { value: "rainy harbor at dusk" } });

		// 1st attempt fails
		await fireEvent.click(dialog.getByRole("button", { name: "그리기" }));
		await waitFor(() => expect(generateSpy).toHaveBeenCalledTimes(1));
		const firstId = generateSpy.mock.calls[0][0].requestId;
		expect(typeof firstId).toBe("string");
		expect(firstId!.length).toBeGreaterThan(8);

		// 2nd attempt with identical prompt reuses exact same requestId
		await fireEvent.click(dialog.getByRole("button", { name: "그리기" }));
		await waitFor(() => expect(generateSpy).toHaveBeenCalledTimes(2));
		const secondId = generateSpy.mock.calls[1][0].requestId;
		expect(secondId).toBe(firstId);

		// Editing prompt resets and issues a fresh requestId
		await fireEvent.input(textbox, { target: { value: "sunny harbor at dawn" } });
		await fireEvent.click(dialog.getByRole("button", { name: "그리기" }));
		await waitFor(() => expect(generateSpy).toHaveBeenCalledTimes(3));
		const thirdId = generateSpy.mock.calls[2][0].requestId;
		expect(typeof thirdId).toBe("string");
		expect(thirdId).not.toBe(firstId);
	}, 15000);
});
