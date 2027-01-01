import { cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/svelte";
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import { t } from "$/i18n/index.svelte";
import { createMockTransport } from "$/lib/ipc/mockTransport";
import { setNarrow } from "../../vitest.setup";
import App from "./App.svelte";

const original = Object.getOwnPropertyDescriptor(HTMLElement.prototype, "scrollIntoView");
const scroll = vi.fn<(seq: string | undefined, options: ScrollIntoViewOptions | undefined) => void>();
beforeEach(() => {
	history.replaceState(null, "", "#/story/story-root");
	localStorage.clear();
	setNarrow(false);
	scroll.mockClear();
	Object.defineProperty(HTMLElement.prototype, "scrollIntoView", {
		configurable: true,
		value: function (this: HTMLElement, options?: ScrollIntoViewOptions) {
			scroll(this.dataset.seq, options);
		},
	});
});
afterEach(() => {
	cleanup();
	if (original) Object.defineProperty(HTMLElement.prototype, "scrollIntoView", original);
	else Reflect.deleteProperty(HTMLElement.prototype, "scrollIntoView");
});

it.each([[90, 0], [90, 80], [0, 1]])("aligns the beginning of a message (%i paragraphs, %i later entries) from Contents", async (paragraphs, later) => {
	const transport = createMockTransport();
	const { commands } = transport;
	const marker = "LONGJUMPTARGET";
	const body = marker + "\n\n" + Array.from({ length: paragraphs }, (_, i) => "Long message paragraph number " + i + ".").join("\n\n");
	const entry = await commands.storyAppendEventV1({
		storyId: "story-root", channel: "scene", kind: "user", actorId: "person-me", audienceIds: ["person-me"], body,
	});
	for (let i = 0; i < later; i++) {
		await commands.storyAppendEventV1({ storyId: "story-root", channel: "scene", kind: "user", actorId: "person-me", audienceIds: ["person-me"], body: "Newer entry " + i });
	}
	const page = vi.spyOn(commands, "storyTimelinePageV1");
	render(App, { transport });
	const aside = within(await screen.findByRole("complementary", { name: t("side.right") }, { timeout: 10000 }));
	await fireEvent.click(aside.getByRole("tab", { name: t("side.chapters") }));
	const main = within(screen.getByRole("main"));
	if (later >= 80) expect(main.queryByText(marker)).toBeNull();
	const field = await aside.findByRole("searchbox", { name: t("chapters.search") });
	await fireEvent.input(field, { target: { value: marker } });
	const row = (await aside.findByText(new RegExp(marker))).closest("button")!;
	expect(row).toHaveAttribute("title", t("moment.open"));
	await fireEvent.click(row);
	await waitFor(() => expect(scroll).toHaveBeenCalledWith(entry.seq, { block: "start" }));
	expect(await main.findByText(marker)).toBeInTheDocument();
	if (later >= 80) expect(page.mock.calls.some(([request]) => request.beforeSeq)).toBe(true);
}, 25000);
