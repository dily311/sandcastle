import { cleanup, fireEvent, render, screen, waitFor } from "@testing-library/svelte";
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import { t } from "$/i18n/index.svelte";
import { createMockTransport } from "$/lib/ipc/mockTransport";
import ExportStory from "./ExportStory.svelte";
import type { StoryRecordV1_Serialize as Story } from "$/lib/bindings";

const { save, openEpub, mockApp } = vi.hoisted(() => ({
	save: vi.fn(async (_name: string, _blob: Blob) => {}),
	openEpub: vi.fn(),
	mockApp: { commands: undefined as unknown, sees: () => true },
}));
vi.mock("../files", () => ({ saveFile: save }));
vi.mock("../state.svelte", () => ({ useApp: () => ({ ...mockApp, collection: { openEpub } }) }));

const story = { id: "story-root", title: "Synthetic book", metaJson: "{}" } as Story;
const format = async (key: "jsonl" | "md" | "txt" | "epub") => {
	await fireEvent.click(screen.getByRole("button", { name: t("export.format") }));
	await fireEvent.click(await screen.findByRole("menuitemradio", { name: t(`export.${key}`) }));
};

beforeEach(() => {
	localStorage.clear();
	save.mockClear();
	openEpub.mockClear();
	mockApp.commands = createMockTransport().commands;
});
afterEach(cleanup);

it("keeps all three ordinary file exports and lets EPUB use the same primary button", async () => {
	render(ExportStory, { story });
	expect(screen.queryByRole("button", { name: t("epub.open") })).toBeNull();
	await fireEvent.click(screen.getByRole("button", { name: t("export.format") }));
	expect(await screen.findAllByRole("menuitemradio")).toHaveLength(4);
	expect(screen.getByRole("menuitemradio", { name: t("export.jsonl") })).toHaveAttribute("aria-checked", "true");
	await fireEvent.click(screen.getByRole("menuitemradio", { name: t("export.jsonl") }));
	const run = screen.getByRole("button", { name: t("export.run") });
	await fireEvent.click(run);
	await waitFor(() => expect(save).toHaveBeenCalledTimes(1));
	expect(save.mock.calls[0][0]).toMatch(/\.jsonl$/);
	await format("md");
	await fireEvent.click(run);
	await waitFor(() => expect(save).toHaveBeenCalledTimes(2));
	expect(save.mock.calls[1][0]).toBe("Synthetic book.md");
	await format("txt");
	await fireEvent.click(run);
	await waitFor(() => expect(save).toHaveBeenCalledTimes(3));
	expect(save.mock.calls[2][0]).toBe("Synthetic book.txt");
	await format("epub");
	expect(screen.getByText(new RegExp("EPUB"))).toHaveTextContent(t("epub.openHelp"));
	expect(openEpub).not.toHaveBeenCalled();
	await fireEvent.click(run);
	expect(openEpub).toHaveBeenCalledWith(story);
	expect(save).toHaveBeenCalledTimes(3);
	expect(localStorage.getItem("sandcastle.export")).toBe("epub");
	cleanup();
	render(ExportStory, { story });
	await fireEvent.click(screen.getByRole("button", { name: t("export.format") }));
	expect(await screen.findByRole("menuitemradio", { name: t("export.epub") })).toHaveAttribute("aria-checked", "true");
});
