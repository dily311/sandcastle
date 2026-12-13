import { fireEvent, render, screen, waitFor } from "@testing-library/svelte";
import { afterEach, beforeEach, describe, expect, it } from "vitest";
import { installInvokeMock, type MockInvokeController } from "$shared/ipc/mock";
import { toasts } from "$shared/stores/toast.svelte";
import { Toasts } from "$shared/ui";
import ImportButton from "./ImportButton.svelte";

describe("ImportButton", () => {
	let mock: MockInvokeController | null = null;

	beforeEach(() => {
		toasts.items = [];
	});

	afterEach(() => {
		mock?.restore();
		mock = null;
		toasts.items = [];
	});

	it("picks files natively, invokes import_file_path, and shows kind + name in a toast", async () => {
		mock = installInvokeMock({
			"plugin:dialog|open": () => ["C:\\cards\\seraphina.png"],
			import_file_path: () => ({ kind: "character", id: "char-1", name: "Seraphina" }),
		});

		render(ImportButton);
		render(Toasts);

		await fireEvent.click(screen.getByRole("button", { name: "파일 가져오기" }));

		await waitFor(() => expect(screen.getByRole("status")).toHaveTextContent("캐릭터 · Seraphina 가져옴"));
		expect(mock.calls.find((c) => c.cmd === "import_file_path")).toEqual({
			cmd: "import_file_path",
			args: { path: "C:\\cards\\seraphina.png" },
		});
	});

	it("shows an error toast when import_file_path rejects", async () => {
		mock = installInvokeMock({
			"plugin:dialog|open": () => ["C:\\cards\\broken.json"],
			import_file_path: () => {
				throw {
					code: "INVALID_INPUT",
					category: "VALIDATION",
					message: "지원하지 않는 파일 형식입니다",
					retryable: false,
				};
			},
		});

		render(ImportButton);
		render(Toasts);

		await fireEvent.click(screen.getByRole("button", { name: "파일 가져오기" }));

		await waitFor(() => expect(screen.getByRole("alert")).toHaveTextContent("지원하지 않는 파일 형식입니다"));
	});
});
