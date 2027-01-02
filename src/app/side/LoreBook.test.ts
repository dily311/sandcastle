import { render, fireEvent } from "@testing-library/svelte";
import { expect, test, vi } from "vitest";
import type { LibraryItemV1_Serialize as Item } from "$/lib/bindings";
import LoreBook from "./LoreBook.svelte";

const { save } = vi.hoisted(() => ({ save: vi.fn() }));
vi.mock("../state.svelte", () => ({ useApp: () => ({ library: { save } }) }));

test("expands the existing lore entry inline, autosaves on collapse, and keeps its original index when filtered", async () => {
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
	expect(screen.queryByRole("button", { name: "저장" })).toBeNull();
	expect(screen.queryByRole("button", { name: "취소" })).toBeNull();
	expect(screen.getByRole("button", { name: "삭제" })).toBeInTheDocument();
	const content = screen.getByDisplayValue("A quiet coast");
	await fireEvent.input(content, { target: { value: "A busy coast" } });
	await fireEvent.click(row);
	expect(save).toHaveBeenCalledTimes(1);
	expect(JSON.parse(save.mock.calls[0][1].dataJson).entries.map((entry: { content: string }) => entry.content)).toEqual(["Hidden when filtered", "A busy coast"]);
	expect(row.getAttribute("aria-expanded")).toBe("false");
});

test("reorders lore entries via the drag grip and updates descending prompt order", async () => {
	save.mockClear();
	const book = { name: "Order book", dataJson: JSON.stringify({ entries: [
		{ comment: "First", content: "One", order: 100 },
		{ comment: "Second", content: "Two", order: 100 },
	] }) } as Item;
	const screen = render(LoreBook, { book });
	const firstGrip = screen.getByRole("button", { name: "First 끌어서 순서 바꾸기" });
	await fireEvent.keyDown(firstGrip, { key: "ArrowDown" });
	expect(save).toHaveBeenCalledTimes(1);
	const saved = JSON.parse(save.mock.calls[0][1].dataJson).entries;
	expect(saved.map((e: { comment: string; order: number }) => [e.comment, e.order])).toEqual([["Second", 2], ["First", 1]]);
});
