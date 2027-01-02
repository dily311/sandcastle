import { cleanup, fireEvent, render, screen, within } from "@testing-library/svelte";
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import { t } from "$/i18n/index.svelte";
import { closeNewest } from "$/ui/overlays";
import ImportDialog from "./ImportDialog.svelte";
import Toasts from "$/ui/Toasts.svelte";
import { showError, showInfo, toasts } from "$/ui/notices.svelte";
import { tick } from "svelte";
import type { Report, Conflict, Asked } from "./imports.svelte";

const { imports } = vi.hoisted(() => ({
	imports: { report: null as Report | null, now: null, asked: null as Asked | null, conflict: null as Conflict | null, close: vi.fn() },
}));
vi.mock("$/app/state.svelte", () => ({ useApp: () => ({ imports, people: [], person: () => undefined }) }));

beforeEach(() => {
	imports.close.mockReset();
	imports.conflict = null;
	imports.asked = null;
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

it("never offers replacement for a chat without a valid preview token", async () => {
	const answer = vi.fn();
	imports.report = null;
	imports.conflict = { file: "archive.zip · Talk", matches: [{ id: "old-story", name: "Talk", updatedAtMs: "42" }], kind: "chat", answer };
	render(ImportDialog);
	const dialog = within(await screen.findByRole("dialog", { name: t("tavern.conflict") }));
	expect(dialog.queryByRole("button", { name: t("tavern.replaceKeepPrevious") })).toBeNull();
	expect(dialog.queryByRole("button", { name: new RegExp(t("tavern.conflictTarget")) })).toBeNull();
	await fireEvent.click(dialog.getByRole("button", { name: t("tavern.keepBoth") }));
	expect(answer).toHaveBeenCalledWith("new");
});

it("expires ordinary notices without closing the post-import conversion decision", async () => {
	render(ImportDialog);
	const dialog = await screen.findByRole("dialog", { name: t("tavern.done") }) as HTMLDialogElement;
	vi.useFakeTimers();
	try {
		render(Toasts);
		showInfo("Imported");
		showError("Unrelated failure", "SAVE_FAILED");
		await tick();
		expect(toasts).toHaveLength(2);
		await vi.advanceTimersByTimeAsync(30000);
		expect(toasts).toHaveLength(0);
		expect(dialog.open).toBe(true);
		expect(within(dialog).getByText("Status candidate")).toBeInTheDocument();
		expect(imports.close).not.toHaveBeenCalled();
		await fireEvent.click(within(dialog).getByRole("button", { name: t("common.close") }));
		expect(imports.close).toHaveBeenCalledTimes(1);
	} finally {
		toasts.length = 0;
		vi.clearAllTimers();
		vi.useRealTimers();
	}
});


it("shows unactivated imported-rule warnings in the actual report", async () => {
	imports.report!.statusCandidates = [];
	const warning = "Example.json: Regex 1: replacement exceeds 4096 bytes; not activated. Original JSON retained.";
	imports.report!.counts.warnings = [warning];
	render(ImportDialog);
	const dialog = await screen.findByRole("dialog", { name: t("tavern.done") });
	expect(within(dialog).getByText(warning)).toBeVisible();
});


it("offers clearly marked placeholder choices when both people are absent", async () => {
	const answer = vi.fn();
	imports.report = null;
	imports.asked = { file: "Missing.jsonl", user: "Reader", character: "Missing Card", duplicateCount: 0, answer };
	render(ImportDialog);
	const dialog = within(await screen.findByRole("dialog", { name: t("tavern.whose") }));
	expect(dialog.getByText(t("tavern.missingPersona"))).toBeVisible();
	expect(dialog.getByText(t("tavern.missingCharacter"))).toBeVisible();
	await fireEvent.click(dialog.getByRole("button", { name: t("tavern.bring") }));
	expect(answer).toHaveBeenCalledWith({ personaId: null, characterId: null });
});


it("shows recoverable replacement only for an explicitly selectable chat target", async () => {
	const answer=vi.fn(); imports.report=null;
	const target={id:"old-story",name:"Talk",updatedAtMs:"42",chatReplaceToken:"confirmed"};
	imports.conflict={file:"archive.zip · Talk",matches:[target],kind:"chat",answer};
	render(ImportDialog);
	const dialog=within(await screen.findByRole("dialog",{name:t("tavern.conflict")}));
	const replace=dialog.getByRole("button",{name:t("tavern.replaceKeepPrevious")});
	expect(replace).toBeDisabled();
	await fireEvent.click(dialog.getByRole("button",{name:new RegExp(t("tavern.conflictTarget"))}));
	await fireEvent.click(await screen.findByRole("option",{name:/Talk/}));
	await fireEvent.click(replace);
	expect(answer).toHaveBeenCalledWith(target);
});
