import { cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/svelte";
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import { createMockTransport } from "$/lib/ipc/mockTransport";
import { setNarrow } from "../../vitest.setup";
import App from "./App.svelte";

beforeEach(() => {
	history.replaceState(null, "", "#/story/story-root");
	localStorage.clear();
	setNarrow(false);
});
afterEach(cleanup);
const id = "story-root";
async function setup() {
	const transport = createMockTransport();
	await transport.commands.appSettingsSetV1({ language: "en" });
	for (const p of await transport.commands.storyListCastV1(id)) if (p.kind !== "persona") await transport.commands.storyRemoveCastMemberV1(id, p.personId);
	await transport.commands.storyAddCastMemberV1(id, "person-yuna");
	for (const [panelId, name, scope, scopeId] of [["hp", "Health", "global", null], ["mood", "Mood", "story", id], ["coins", "Coins", "character", "person-yuna"]] as const) {
		await transport.commands.libraryUpsertV1({ id: panelId, kind: "status_panel", name, scope, scopeId, enabled: true, sortOrder: 0, dataJson: JSON.stringify({ template: `<p>${name} value</p>`, variables: [] }) });
	}
	vi.spyOn(transport.commands, "storyVariablesV1").mockResolvedValue({ variables: [], panels: [
		{ itemId: "hp", name: "Health", html: "<p>Health value</p>" }, { itemId: "mood", name: "Mood", html: "<p>Mood value</p>" }, { itemId: "coins", name: "Coins", html: "<p>Coins value</p>" },
	] });
	return transport;
}
const displays = (panelId: string, place: string, emoji?: string) => ({ panelId, place, ...(emoji ? { emoji } : {}) });

it("shows only selected panels in each placement and removes the display for an explicit empty selection", async () => {
	const transport = await setup();
	await transport.commands.storyUpdateV1({ id, metaPatchJson: JSON.stringify({ statusDisplays: [displays("hp", "inline"), displays("mood", "sticker", "🌱"), displays("coins", "frame")] }) });
	render(App, { transport });
	await screen.findByRole("heading", { name: "Bookstore Saturday" });
	const mood = await screen.findByRole("button", { name: "Show status: Mood" });
	expect(mood).toHaveTextContent("🌱");
	const frame = await screen.findByRole("group", { name: "Status frame" });
	expect(within(frame).getByRole("button", { name: "Show status: Coins" })).toBeInTheDocument();
	await waitFor(() => expect(document.querySelector('iframe[title="Health"]')).not.toBeNull());
	expect(document.querySelector('iframe[title="Coins"]')).toBeNull();
	await fireEvent.click(mood);
	const popup = await screen.findByRole("dialog", { name: "Show status: Mood" });
	await waitFor(() => expect(popup.querySelector('iframe[title="Mood"]')).not.toBeNull());
	expect(popup.querySelector('iframe[title="Health"]')).toBeNull();
	expect(within(popup).queryByRole("radiogroup")).toBeNull();
	await fireEvent.click(mood);
	const side = within(await screen.findByRole("complementary", { name: "Story details" }));
	await fireEvent.click(side.getByRole("button", { name: "Story settings" }));
	const settings = within(await screen.findByRole("dialog", { name: "Story settings" }));
	await fireEvent.click(settings.getByRole("button", { name: "Hide all status panels" }));
	await waitFor(async () => expect(JSON.parse((await transport.commands.storyListV1(false)).find(s => s.id === id)!.metaJson).statusDisplays).toEqual([]));
	await fireEvent.click(settings.getByRole("button", { name: "Close" }));
	await waitFor(() => expect(screen.queryByRole("button", { name: "Show status: Mood" })).toBeNull());
	expect(screen.queryByRole("group", { name: "Status frame" })).toBeNull();
	expect(document.querySelector('iframe[title="Health"]')).toBeNull();
});

it.each([ ["character", false, true], [[], false, false], ["character", true, false], [[displays("hp", "top")], false, true] ] as const)("uses character defaults only for single-cast inheritance (%s, %s)", async (config, multi, shown) => {
	const transport = await setup();
	await transport.commands.storyUpdatePersonV1({ id: "person-yuna", metaJson: JSON.stringify({ statusDisplays: [displays("hp", "top")] }) });
	if (multi) await transport.commands.storyAddCastMemberV1(id, "person-minji");
	await transport.commands.storyUpdateV1({ id, metaPatchJson: JSON.stringify({ statusDisplays: config }) });
	render(App, { transport });
	await screen.findByRole("heading", { name: "Bookstore Saturday" });
	if (shown) expect(await screen.findByRole("button", { name: "Show status: Health" })).toBeInTheDocument();
	else await waitFor(() => {
		expect(screen.queryByRole("button", { name: "Show status: Health" })).toBeNull();
		expect(screen.queryByRole("button", { name: "Show status" })).toBeNull();
	});
});
it("edits a character's defaults, selects a saved image, and applies them to a single-character story", async () => {
	const transport = await setup();
	const image = await transport.commands.blobPutV1({ mimeType: "image/png", dataB64: btoa("synthetic image"), scope: { kind: "global" } });
	history.replaceState(null, "", "#/characters/person-yuna/edit");
	render(App, { transport });
	const config = within(await screen.findByRole("region", { name: "Status panel display" }));
	expect(config.queryByRole("switch", { name: "Show Mood" })).toBeNull();
	await fireEvent.click(config.getByRole("switch", { name: "Show Coins" }));
	const placement = await config.findByRole("combobox", { name: "Placement of Coins" });
	await fireEvent.change(placement, { target: { value: "top" } });
	await fireEvent.click(config.getByRole("button", { name: "Choose image for Coins" }));
	const picker = within(await screen.findByRole("dialog", { name: "Choose existing image" }));
	await fireEvent.click(await picker.findByRole("button", { name: `Select image ${image.sha256.slice(0, 12)}` }));
	await waitFor(async () => expect(JSON.parse((await transport.commands.storyListPeopleV1(false)).find(p => p.id === "person-yuna")!.metaJson).statusDisplays).toEqual([{ panelId: "coins", place: "top", blobSha256: image.sha256 }]));
	location.hash = "#/story/story-root";
	expect(await screen.findByRole("button", { name: "Show status: Coins" })).toBeInTheDocument();
});

it("forks story-owned panels with their copied IDs and keeps the parent's selection unchanged", async () => {
	const transport = await setup();
	const initial = [displays("mood", "frame"), displays("hp", "top"), displays("missing", "top")];
	await transport.commands.storyUpdateV1({ id, metaPatchJson: JSON.stringify({ statusDisplays: initial }) });
	render(App, { transport });
	await screen.findByRole("button", { name: "Show status: Mood" });
	const main = within(screen.getByRole("main"));
	await fireEvent.click(await main.findByRole("button", { name: "Menu of Me's entry" }));
	await fireEvent.click(await main.findByRole("menuitem", { name: "Branch from here" }));
	const ask = within(await screen.findByRole("dialog"));
	await fireEvent.input(ask.getByRole("textbox"), { target: { value: "Status branch" } });
	await fireEvent.click(ask.getByRole("button", { name: "Save" }));
	await screen.findByRole("heading", { level: 1, name: "Status branch" });
	const stories = await transport.commands.storyListV1(false);
	const branch = stories.find(s => s.title === "Status branch")!;
	const copy = (await transport.commands.libraryListV1("status_panel", false)).find(p => p.scopeId === branch.id && p.name === "Mood")!;
	expect(copy.id).not.toBe("mood");
	expect(JSON.parse(branch.metaJson).statusDisplays).toEqual([displays(copy.id, "frame"), displays("hp", "top")]);
	expect(JSON.parse(stories.find(s => s.id === id)!.metaJson).statusDisplays).toEqual(initial);
	expect(await screen.findByRole("button", { name: "Show status: Mood" })).toBeInTheDocument();
	expect(await screen.findByRole("button", { name: "Show status: Health" })).toBeInTheDocument();
	const side = within(await screen.findByRole("complementary", { name: "Story details" }));
	await fireEvent.click(side.getByRole("button", { name: "Story settings" }));
	const settings = within(await screen.findByRole("dialog", { name: "Story settings" }));
	await fireEvent.click(settings.getByRole("button", { name: "Hide all status panels" }));
	await waitFor(async () => expect(JSON.parse((await transport.commands.storyListV1(false)).find(s => s.id === branch.id)!.metaJson).statusDisplays).toEqual([]));
	await fireEvent.click(settings.getByRole("button", { name: "Close" }));
	location.hash = "#/story/story-root";
	expect(await screen.findByRole("button", { name: "Show status: Mood" })).toBeInTheDocument();
	expect(await screen.findByRole("button", { name: "Show status: Health" })).toBeInTheDocument();
});

it.each([false, true])("new ordinary stories select character inheritance only for a single cast (%s)", async multi => {
	const transport = await setup();
	await transport.commands.storyUpdatePersonV1({ id: "person-yuna", metaJson: JSON.stringify({ statusDisplays: [displays("hp", "top")] }) });
	history.replaceState(null, "", "#/stories");
	render(App, { transport });
	await fireEvent.click(await screen.findByRole("button", { name: "New chat" }));
	const dialog = within(await screen.findByRole("dialog", { name: "New chat" }));
	await fireEvent.input(dialog.getByRole("textbox", { name: "Title" }), { target: { value: "New status story" } });
	await fireEvent.click(dialog.getByRole("checkbox", { name: "Yuna" }));
	if (multi) await fireEvent.click(dialog.getByRole("checkbox", { name: "Minji" }));
	await fireEvent.click(dialog.getByRole("button", { name: "Create" }));
	await screen.findByRole("heading", { name: "New status story", level: 1 });
	const story = (await transport.commands.storyListV1(false)).find(s => s.title === "New status story")!;
	expect(JSON.parse(story.metaJson).statusDisplays).toEqual(multi ? [] : "character");
	if (!multi) expect(await screen.findByRole("button", { name: "Show status: Health" })).toBeInTheDocument();
	else expect(screen.queryByRole("button", { name: "Show status" })).toBeNull();
});
it("does not fall back to other panels or the old global status button when the selected panel is removed", async () => {
	const transport = await setup();
	await transport.commands.storyUpdateV1({ id, metaPatchJson: JSON.stringify({ statusDisplays: [displays("mood", "top")] }) });
	await transport.commands.libraryDeleteV1(["mood"], null, null);
	render(App, { transport });
	await screen.findByRole("heading", { name: "Bookstore Saturday" });
	const side = within(await screen.findByRole("complementary", { name: "Story details" }));
	await fireEvent.click(side.getByRole("button", { name: "Story settings" }));
	const settings = within(await screen.findByRole("dialog", { name: "Story settings" }));
	await settings.findByRole("switch", { name: "Show Health" });
	expect(settings.queryByRole("switch", { name: "Show Mood" })).toBeNull();
	await fireEvent.click(settings.getByRole("button", { name: "Close" }));
	expect(screen.queryByRole("button", { name: /Show status/ })).toBeNull();
});
