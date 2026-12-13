import { fireEvent, render, screen, waitFor } from "@testing-library/svelte";
import { afterEach, beforeEach, describe, expect, it } from "vitest";
import { installInvokeMock, type MockInvokeController } from "$shared/ipc/mock";
import { toasts } from "$shared/stores/toast.svelte";
import { Toasts } from "$shared/ui";
import ImportButton from "./ImportButton.svelte";

function makeFile(name: string, bytes: number[], type: string): File {
	const data = new Uint8Array(bytes);
	const file = new File([data], name, { type });
	if (typeof file.arrayBuffer !== "function") {
		Object.defineProperty(file, "arrayBuffer", {
			value: async () => data.buffer.slice(data.byteOffset, data.byteOffset + data.byteLength),
		});
	}
	return file;
}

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

	it("reads file bytes, invokes import_file, and shows kind + name in a toast", async () => {
		mock = installInvokeMock({
			import_file: () => ({ kind: "character", id: "char-1", name: "Seraphina" }),
		});

		const { container } = render(ImportButton);
		render(Toasts);

		const input = container.querySelector<HTMLInputElement>('input[type="file"]')!;
		expect(input).not.toBeNull();
		expect(input.accept).toContain(".png");
		expect(input.accept).toContain(".json");

		const file = makeFile("seraphina.png", [137, 80, 78, 71], "image/png");
		await fireEvent.change(input, { target: { files: [file] } });

		await waitFor(() => expect(screen.getByRole("status")).toHaveTextContent("캐릭터 · Seraphina 가져옴"));
		expect(mock.calls).toEqual([
			{
				cmd: "import_file",
				args: { fileName: "seraphina.png", bytes: [137, 80, 78, 71] },
			},
		]);
	});

	it("shows an error toast when import_file rejects", async () => {
		mock = installInvokeMock({
			import_file: () => {
				throw {
					code: "INVALID_INPUT",
					category: "VALIDATION",
					message: "지원하지 않는 파일 형식입니다",
					retryable: false,
				};
			},
		});

		const { container } = render(ImportButton);
		render(Toasts);

		const input = container.querySelector<HTMLInputElement>('input[type="file"]')!;
		const file = makeFile("broken.json", [123, 125], "application/json");
		await fireEvent.change(input, { target: { files: [file] } });

		await waitFor(() => expect(screen.getByRole("alert")).toHaveTextContent("지원하지 않는 파일 형식입니다"));
	});
});
