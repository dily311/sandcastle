import { fireEvent, render, screen, waitFor, within } from "@testing-library/svelte";
import { afterEach, beforeEach, describe, expect, it } from "vitest";
import "$/lib/utils/i18n";
import type { PromptPresetDetail_Serialize as Detail, PromptPresets_Serialize as Preset } from "$/ipc/bindings";
import { installInvokeMock, type MockInvokeController } from "$shared/ipc/mock";
import { appSetting } from "$shared/stores/appSetting.svelte";
import { toasts } from "$shared/stores/toast.svelte";
import { ConfirmHost } from "$shared/ui";
import PresetSection from "./PresetSection.svelte";

const preset: Preset = {
	id: "p1",
	name: "청사과",
	description: null,
	presetType: "chat_completion",
	sourceFormat: "sillytavern",
	configJson: { temp_openai: 0.8 },
	settingsJson: null,
	compatibilityJson: null,
	createdAt: "2026-12-14T00:00:00Z",
	updatedAt: "2026-12-14T00:00:00Z",
};

const detail: Detail = {
	preset,
	blocks: [
		{ id: "p1:0", presetId: "p1", name: "Main", identifier: "main", blockType: "text", role: "system", content: "Write vividly.", enabled: true, position: "relative", depth: 0, sortOrder: 0, triggersJson: [], extraJson: null },
		{ id: "p1:1", presetId: "p1", name: "Chat History", identifier: "chatHistory", blockType: "marker", role: "system", content: "", enabled: true, position: "relative", depth: 0, sortOrder: 1, triggersJson: [], extraJson: null },
	],
};

describe("preset settings (1.0 PresetSection)", () => {
	let mock: MockInvokeController | null = null;

	beforeEach(() => {
		appSetting.reset();
		toasts.items = [];
	});

	afterEach(() => {
		mock?.restore();
		mock = null;
	});

	it("lists presets, opens the editor, and saves the edited values over the imported settings", async () => {
		mock = installInvokeMock((cmd, args) => {
			switch (cmd) {
				case "list_prompt_presets":
					return [preset];
				case "get_prompt_preset":
					return detail;
				case "save_prompt_preset":
					return { ...detail, preset: { ...preset, name: (args?.preset as { name: string }).name } };
				case "get_app_setting":
					return { selectedPreset: "" };
				default:
					return [];
			}
		});

		render(PresetSection);
		expect(await screen.findByText("청사과")).toBeInTheDocument();

		await fireEvent.click(screen.getByRole("button", { name: "편집" }));
		await screen.findByText("Main");
		await fireEvent.click(screen.getByRole("button", { name: "저장" }));

		await waitFor(() => expect(mock!.calls.some((c) => c.cmd === "save_prompt_preset")).toBe(true));
		const saved = mock.calls.find((c) => c.cmd === "save_prompt_preset")!.args as {
			preset: { settingsJson: Record<string, unknown>; configJson: Record<string, unknown> };
			blocks: { identifier: string }[];
		};
		expect(saved.preset.configJson).toEqual({ temp_openai: 0.8 });
		expect(saved.preset.settingsJson.stream).toBe(true);
		expect(saved.blocks.map((b) => b.identifier)).toEqual(["main", "chatHistory"]);
	});

	it("deleting a preset calls delete and clears it as the default", async () => {
		let list = [preset];
		mock = installInvokeMock((cmd, args) => {
			switch (cmd) {
				case "list_prompt_presets":
					return list;
				case "delete_prompt_preset":
					list = list.filter((p) => p.id !== args?.id);
					return null;
				case "get_app_setting":
					return { selectedPreset: "p1" };
				case "update_app_setting":
					return { selectedPreset: "" };
				default:
					return [];
			}
		});

		render(ConfirmHost);
		render(PresetSection);
		await screen.findByText("청사과");
		await fireEvent.click(screen.getByRole("button", { name: "삭제" }));
		const confirm = await screen.findByRole("dialog");
		await fireEvent.click(within(confirm).getByRole("button", { name: "삭제" }));

		await waitFor(() => expect(mock!.calls.find((c) => c.cmd === "delete_prompt_preset")?.args).toEqual({ id: "p1" }));
		await waitFor(() => expect(mock!.calls.some((c) => c.cmd === "update_app_setting")).toBe(true));
	});
});
