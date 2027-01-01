import { render, fireEvent } from "@testing-library/svelte";
import { expect, test, vi } from "vitest";
import type { LibraryItemV1_Serialize as Item } from "$/lib/bindings";
import LoreBook from "./LoreBook.svelte";

const { save } = vi.hoisted(() => ({ save: vi.fn() }));
vi.mock("../state.svelte", () => ({ useApp: () => ({ library: { save } }) }));

test("expands the existing lore entry inline and keeps its original index when filtered", async () => {
	save.mockClear();
	const book = { name: "Test book", dataJson: JSON.stringify({ entries: [
		{ comment: "Other", content: "Hidden when filtered" },
		{ comment: "Harbor", content: "A quiet coast", keys: ["sea"] },
	] }) } as Item;
	const screen = render(LoreBook, { book, words: "harbor" });
	expect(screen.queryByRole("textbox")).toBeNull();
	const row = screen.getByRole("button", { name: /Harbor/ });
	expect(row.getAttribute("aria-expanded")).toBe("false");
	await fireEvent.click(row);
	expect(row.getAttribute("aria-expanded")).toBe("true");
	expect(screen.queryByRole("dialog")).toBeNull();
	const content = screen.getByDisplayValue("A quiet coast");
	await fireEvent.input(content, { target: { value: "A busy coast" } });
	const form = content.closest("form");
	expect(form).not.toBeNull();
	await fireEvent.submit(form!);
	expect(JSON.parse(save.mock.calls[0][1].dataJson).entries.map((entry: { content: string }) => entry.content)).toEqual(["Hidden when filtered", "A busy coast"]);
	expect(row.getAttribute("aria-expanded")).toBe("false");
});
