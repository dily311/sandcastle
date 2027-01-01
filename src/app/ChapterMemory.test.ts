import { cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/svelte";
import { afterEach, beforeEach, expect, it } from "vitest";
import { createMockTransport } from "$/lib/ipc/mockTransport";
import { setNarrow } from "../../vitest.setup";
import App from "./App.svelte";

beforeEach(() => {
	history.replaceState(null, "", "#/story/story-root");
	localStorage.clear();
	setNarrow(false);
});
afterEach(cleanup);

it("keeps a chapter-specific original count with its summary and restores the global default", async () => {
	const transport = createMockTransport();
	await transport.commands.appSettingsSetV1({ language: "en" });
	await transport.commands.chapterSplitV1({ storyId: "story-root", afterSeq: "1", title: "Second", audienceIds: ["person-me"] });
	await transport.commands.storyUpdateV1({ id: "story-root", metaPatchJson: JSON.stringify({ chapters: { summaries: { "0": { text: "They met at sea.", off: false } }, opening: "Opening" } }) });
	render(App, { transport });
	const side = within(await screen.findByRole("complementary", { name: "Story details" }, { timeout: 12000 }));
	await fireEvent.click(side.getByRole("tab", { name: "Memory" }));
	const first = within(await side.findByRole("article", { name: "Opening" }));
	await fireEvent.click(first.getByRole("button", { name: /Opening/ }));
	const choice = await first.findByRole("combobox", { name: "Original messages with summary" });
	const meta = async () => JSON.parse((await transport.commands.storyListV1(false)).find(s => s.id === "story-root")!.metaJson).chapters;
	expect(choice).toHaveValue("");
	await fireEvent.change(choice, { target: { value: "10" } });
	await waitFor(async () => expect((await meta()).summaries["0"]).toEqual({ text: "They met at sea.", off: false, recent: 10 }));
	expect((await meta()).opening).toBe("Opening");
	expect((await transport.commands.appSettingsGetV1()).chapterRecent).toBe(8);
	await fireEvent.click(first.getByRole("switch", { name: "Use the summary of Opening" }));
	await waitFor(async () => expect((await meta()).summaries["0"]).toEqual({ text: "They met at sea.", off: true, recent: 10 }));
	expect(first.queryByRole("combobox", { name: "Original messages with summary" })).toBeNull();
	await fireEvent.click(first.getByRole("switch", { name: "Use the summary of Opening" }));
	const again = await first.findByRole("combobox", { name: "Original messages with summary" });
	expect(again).toHaveValue("10");
	await fireEvent.change(again, { target: { value: "" } });
	await waitFor(async () => expect((await meta()).summaries["0"]).toEqual({ text: "They met at sea.", off: false }));
});
