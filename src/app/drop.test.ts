import { fireEvent, render, screen, waitFor } from "@testing-library/svelte";
import { afterEach, beforeEach, describe, expect, it } from "vitest";
import "$/lib/utils/i18n";
import CharacterGallery from "$/features/character/CharacterGallery.svelte";
import { library } from "$/features/character/library.svelte";
import PresetSection from "$/features/settings/PresetSection.svelte";
import { installInvokeMock, type MockInvokeController } from "$shared/ipc/mock";
import { appSetting } from "$shared/stores/appSetting.svelte";
import { toasts } from "$shared/stores/toast.svelte";
import { Toasts } from "$shared/ui";
import DropLayer from "./DropLayer.svelte";
import { drops } from "./drop.svelte";

const t = (label: string, extra: object = {}) => ({ label, accept: () => true, ondrop: () => {}, ...extra });

function makeDragEvent(type: string, files: File[] = []): Event {
	const ev = new Event(type, { bubbles: true, cancelable: true });
	Object.defineProperty(ev, "clientX", { value: 10 });
	Object.defineProperty(ev, "clientY", { value: 10 });
	Object.defineProperty(ev, "dataTransfer", {
		value: {
			types: ["Files"],
			files,
			dropEffect: "none",
		},
	});
	return ev;
}

describe("drops.targetAt: 영역별 받기", () => {
	it("영역 안에서는 그 영역의 대상이, 밖에서는 영역 없는 대상이 받는다", () => {
		const a = document.createElement("div");
		const inA = document.createElement("span");
		a.appendChild(inA);
		const outside = document.createElement("div");
		document.body.append(a, outside);
		const offAll = drops.register(t("전체"));
		const offA = drops.register(t("A 영역", { zone: () => a }));
		expect(drops.targetAt(inA)?.label).toBe("A 영역");
		expect(drops.targetAt(outside)?.label).toBe("전체");
		offA();
		expect(drops.targetAt(inA)?.label).toBe("전체");
		offAll();
		a.remove();
		outside.remove();
	});

	it("영역만 있는 대상은 영역 밖에서 받지 않는다", () => {
		const a = document.createElement("div");
		const outside = document.createElement("div");
		document.body.append(a, outside);
		const off = drops.register(t("읽기", { zone: () => a }));
		expect(drops.targetAt(a)?.label).toBe("읽기");
		expect(drops.targetAt(outside)).toBeNull();
		expect(drops.targetAt(null)).toBeNull();
		off();
		a.remove();
		outside.remove();
	});

	it("겹치는 영역은 priority가 높은 것", () => {
		const a = document.createElement("div");
		document.body.append(a);
		const o1 = drops.register(t("낮음", { zone: () => a, priority: 1 }));
		const o2 = drops.register(t("높음", { zone: () => a, priority: 2 }));
		expect(drops.targetAt(a)?.label).toBe("높음");
		o1();
		o2();
		a.remove();
	});
});

describe("DropLayer integration", () => {
	let mock: MockInvokeController | null = null;

	beforeEach(() => {
		library.reset();
		appSetting.reset();
		toasts.items = [];
		drops.dragging = false;
		drops.over = null;
	});

	afterEach(() => {
		mock?.restore();
		mock = null;
		toasts.items = [];
		drops.dragging = false;
		drops.over = null;
	});

	it("shows the registered label while dragging and ignores non-accepted files", async () => {
		mock = installInvokeMock((cmd) => {
			if (cmd === "list_prompt_presets") return [];
			if (cmd === "get_app_setting") return { selectedPreset: "" };
			return [];
		});

		render(DropLayer);
		render(Toasts);
		render(PresetSection);

		window.dispatchEvent(makeDragEvent("dragenter"));
		await waitFor(() => expect(screen.getByText("프리셋 가져오기")).toBeInTheDocument());

		const badFile = new File(["nope"], "notes.txt", { type: "text/plain" });
		window.dispatchEvent(makeDragEvent("drop", [badFile]));

		await waitFor(() => expect(screen.queryByText("프리셋 가져오기")).not.toBeInTheDocument());
		expect(mock.calls.some((c) => c.cmd === "store_dropped_file")).toBe(false);
		expect(mock.calls.some((c) => c.cmd === "import_file_path")).toBe(false);
		await waitFor(() => expect(toasts.items.length).toBeGreaterThan(0));
	});

	it("dropping a .zip on the gallery asset area calls storeDroppedFile then startAssetZip", async () => {
		mock = installInvokeMock((cmd) => {
			switch (cmd) {
				case "list_character_images":
					return [];
				case "get_character_asset_version":
					return null;
				case "store_dropped_file":
					return "C:\\temp\\sandcastle-drop\\sprites.zip";
				case "start_asset_zip":
					queueMicrotask(() => {
						mock?.emitEvent("asset-zip-progress", {
							jobId: "job-drop-1",
							done: 1,
							total: 1,
							failed: 0,
							finished: true,
							cancelled: false,
						});
					});
					return "job-drop-1";
				default:
					return [];
			}
		});

		render(DropLayer);
		render(CharacterGallery, { props: { charId: "char-1" } });

		await fireEvent.click(screen.getByRole("radio", { name: /에셋 관리/ }));
		expect(screen.getByRole("button", { name: "ZIP" })).toBeInTheDocument();

		window.dispatchEvent(makeDragEvent("dragenter"));
		await waitFor(() => expect(screen.getByText("캐릭터 에셋에 넣기")).toBeInTheDocument());

		const zip = new File([new Uint8Array([80, 75, 3, 4])], "sprites.zip", { type: "application/zip" });
		window.dispatchEvent(makeDragEvent("drop", [zip]));

		await waitFor(() => expect(mock!.calls.some((c) => c.cmd === "start_asset_zip")).toBe(true));

		const storeIdx = mock.calls.findIndex((c) => c.cmd === "store_dropped_file");
		const zipIdx = mock.calls.findIndex((c) => c.cmd === "start_asset_zip");
		expect(storeIdx).toBeGreaterThanOrEqual(0);
		expect(zipIdx).toBeGreaterThan(storeIdx);
		expect(mock.calls[storeIdx].args).toMatchObject({
			name: "sprites.zip",
			keep: false,
			appendTo: null,
		});
		expect(mock.calls[zipIdx].args).toEqual({
			characterId: "char-1",
			zipPath: "C:\\temp\\sandcastle-drop\\sprites.zip",
		});
	});

	it("clicking ZIP button shows progress bar and supports cancelling via cancelAssetZip", async () => {
		mock = installInvokeMock((cmd) => {
			switch (cmd) {
				case "list_character_images":
					return [];
				case "get_character_asset_version":
					return null;
				case "plugin:dialog|open":
					return "C:\\downloads\\pack.zip";
				case "start_asset_zip":
					queueMicrotask(() => {
						mock?.emitEvent("asset-zip-progress", {
							jobId: "job-cancel-1",
							done: 24,
							total: 100,
							failed: 0,
							finished: false,
							cancelled: false,
						});
					});
					return "job-cancel-1";
				case "cancel_asset_zip":
					queueMicrotask(() => {
						mock?.emitEvent("asset-zip-progress", {
							jobId: "job-cancel-1",
							done: 24,
							total: 100,
							failed: 0,
							finished: true,
							cancelled: true,
						});
					});
					return true;
				default:
					return [];
			}
		});

		render(CharacterGallery, { props: { charId: "char-1" } });
		await fireEvent.click(screen.getByRole("radio", { name: /에셋 관리/ }));
		await fireEvent.click(screen.getByRole("button", { name: "ZIP" }));

		await waitFor(() =>
			expect(mock!.calls.find((c) => c.cmd === "start_asset_zip")?.args).toEqual({
				characterId: "char-1",
				zipPath: "C:\\downloads\\pack.zip",
			}),
		);

		await waitFor(() => expect(screen.getByText(/24 \/ 100/)).toBeInTheDocument());
		expect(screen.getByRole("button", { name: "ZIP" })).toBeDisabled();

		await fireEvent.click(screen.getByRole("button", { name: "취소" }));
		await waitFor(() =>
			expect(mock!.calls.find((c) => c.cmd === "cancel_asset_zip")?.args).toEqual({
				jobId: "job-cancel-1",
			}),
		);
		await waitFor(() => expect(screen.queryByText(/24 \/ 100/)).not.toBeInTheDocument());
		expect(screen.getByRole("button", { name: "ZIP" })).not.toBeDisabled();
	});

	it("dropping a .json on the preset section calls storeDroppedFile then importFilePath", async () => {
		mock = installInvokeMock((cmd) => {
			switch (cmd) {
				case "list_prompt_presets":
					return [];
				case "get_app_setting":
					return { selectedPreset: "" };
				case "store_dropped_file":
					return "C:\\temp\\sandcastle-drop\\preset.json";
				case "import_file_path":
					return { kind: "preset", id: "p-new", name: "새 프리셋" };
				default:
					return [];
			}
		});

		render(DropLayer);
		render(PresetSection);

		const file = new File(['{"name":"새 프리셋"}'], "preset.json", { type: "application/json" });
		window.dispatchEvent(makeDragEvent("dragenter", [file]));
		await waitFor(() => expect(screen.getByText("프리셋 가져오기")).toBeInTheDocument());

		window.dispatchEvent(makeDragEvent("drop", [file]));

		await waitFor(() => expect(mock!.calls.some((c) => c.cmd === "import_file_path")).toBe(true));

		const storeIdx = mock.calls.findIndex((c) => c.cmd === "store_dropped_file");
		const importIdx = mock.calls.findIndex((c) => c.cmd === "import_file_path");
		expect(storeIdx).toBeGreaterThanOrEqual(0);
		expect(importIdx).toBeGreaterThan(storeIdx);
		expect(mock.calls[storeIdx].args).toMatchObject({
			name: "preset.json",
			keep: false,
			appendTo: null,
		});
		expect(mock.calls[importIdx].args).toEqual({
			path: "C:\\temp\\sandcastle-drop\\preset.json",
		});
	});
});
