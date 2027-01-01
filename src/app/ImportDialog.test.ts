import { cleanup, fireEvent, render, screen, within } from "@testing-library/svelte";
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import { t } from "$/i18n/index.svelte";
import { closeNewest } from "$/ui/overlays";
import ImportDialog from "./ImportDialog.svelte";
import type { Report } from "./imports.svelte";

const { imports } = vi.hoisted(() => ({
	imports: { report: null as Report | null, now: null, asked: null, close: vi.fn() },
}));
vi.mock("$/app/state.svelte", () => ({ useApp: () => ({ imports, people: [] }) }));

beforeEach(() => {
	imports.close.mockReset();
	imports.report = {
		counts: { characters: 0, personas: 0, chats: 0, lorebooks: 0, presets: 0, regexSets: 1, quickReplies: 0, images: 0, warnings: [] },
		people: [], stories: [], failed: [], regexItemIds: ["regex-1"],
		statusCandidates: [{ itemId: "regex-1", scriptIndex: 0, sourceHash: "hash", name: "Status candidate", eligibility: "automatic", variableCount: 1, alreadyConverted: false }],
	};
});
afterEach(cleanup);

it("keeps conversion suggestions open until explicitly closed", async () => {
	render(ImportDialog);
	const dialog = await screen.findByRole("dialog", { name: t("tavern.done") }) as HTMLDialogElement;
	expect(within(dialog).getByText("Status candidate")).toBeInTheDocument();
	expect(within(dialog).queryByRole("button", { name: t("sync.fine") })).toBeNull();
	await fireEvent.click(dialog);
	expect(dialog.open).toBe(true);
	expect(imports.close).not.toHaveBeenCalled();
	const cancel = new Event("cancel", { cancelable: true });
	dialog.dispatchEvent(cancel);
	expect(cancel.defaultPrevented).toBe(true);
	expect(closeNewest()).toBe(true);
	expect(dialog.open).toBe(true);
	expect(imports.close).not.toHaveBeenCalled();
	await fireEvent.click(within(dialog).getByRole("button", { name: t("common.close") }));
	expect(imports.close).toHaveBeenCalledTimes(1);
});

it("keeps ordinary import reports dismissible by the backdrop", async () => {
	imports.report!.statusCandidates = [];
	render(ImportDialog);
	const dialog = await screen.findByRole("dialog", { name: t("tavern.done") });
	await fireEvent.click(dialog);
	expect(imports.close).toHaveBeenCalledTimes(1);
});
