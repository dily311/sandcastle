import { cleanup, render, screen, waitFor, fireEvent, within } from "@testing-library/svelte";
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import { t } from "$/i18n/index.svelte";
import { createMockTransport } from "$/lib/ipc/mockTransport";
import { setNarrow } from "../../vitest.setup";
import App from "./App.svelte";

beforeEach(() => {
	history.replaceState(null, "", "#/story/story-root");
	localStorage.clear();
	setNarrow(false);
});
afterEach(() => { cleanup(); vi.restoreAllMocks(); });

it("keeps surrounding chat prose selectable and editable, and isolates only the two HTML blocks", async () => {
	const transport = createMockTransport();
	await transport.commands.appSettingsSetV1({ externalMedia: false });
	const ask = vi.spyOn(transport.commands, "htmlViewV1");
	const body = "**Before card**\n\n```html\n<div>Tea menu</div>\n```\n\nBetween cards\n\n```html\n<section>Opening hours</section>\n```\n\n*After card*";
	const event = await transport.commands.storyAppendEventV1({ storyId: "story-root", channel: "scene", kind: "assistant", actorId: "person-yuna", audienceIds: ["person-me", "person-yuna"], body });
	render(App, { transport });
	await screen.findByRole("complementary", { name: t("side.right") }, { timeout: 15000 });
	const main = within(screen.getByRole("main"));
	const first = await main.findByText("Before card", {}, { timeout: 10000 });
	const message = first.closest<HTMLElement>("[data-seq]")!;
	expect(message.dataset.seq).toBe(event.seq);
	expect(first.tagName).toBe("STRONG");
	expect(within(message).getByText("Between cards")).toBeInTheDocument();
	expect(within(message).getByText("After card").tagName).toBe("EM");
	const frames = within(message).getAllByTitle(t("entry.page")) as HTMLIFrameElement[];
	expect(frames).toHaveLength(2);
	expect(frames[0].srcdoc).toContain("Tea menu");
	expect(frames[1].srcdoc).toContain("Opening hours");
	expect(ask).not.toHaveBeenCalled();
	await fireEvent.click(within(message).getByRole("button", { name: t("entry.edit") }));
	await waitFor(() => expect(within(message).getByRole("textbox", { name: t("entry.edit") })).toHaveValue(body));
});
