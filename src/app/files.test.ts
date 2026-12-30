import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type { commands as Commands } from "$/lib/bindings";

const tauri = vi.hoisted(() => ({ on: false }));
vi.mock("@tauri-apps/api/core", async original => ({ ...(await original<object>()), isTauri: () => tauri.on }));
const { saveWritten } = await import("./files");

/** A written file read back in three pieces. */
function engine() {
	const pieces = ["AAAA", "BBBB", "CCCC"];
	const fileReadV1 = vi.fn(async (_path: string, offset: string) => {
		const at = Number(offset);
		return { dataBase64: btoa(pieces[at]), nextOffset: at + 1 < pieces.length ? String(at + 1) : null };
	});
	const fileSaveWrittenV1 = vi.fn(async () => true);
	return { commands: { fileReadV1, fileSaveWrittenV1 } as unknown as typeof Commands, fileReadV1, fileSaveWrittenV1 };
}

beforeEach(() => {
	tauri.on = false;
	delete window.SandcastleFiles;
	delete (window as { showSaveFilePicker?: unknown }).showSaveFilePicker;
});
afterEach(() => {
	delete window.SandcastleFiles;
	delete (window as { showSaveFilePicker?: unknown }).showSaveFilePicker;
	vi.unstubAllGlobals();
});

describe("만든 파일 내보내기", () => {
	it("윈도우 앱에서는 파일을 웹뷰로 읽지 않고 엔진이 디스크에서 디스크로 옮긴다", async () => {
		tauri.on = true;
		const { commands, fileReadV1, fileSaveWrittenV1 } = engine();
		await saveWritten(commands, "out/1/backup.scbackup", "backup.scbackup", "application/octet-stream");
		expect(fileSaveWrittenV1).toHaveBeenCalledWith("out/1/backup.scbackup", "backup.scbackup");
		expect(fileReadV1).not.toHaveBeenCalled();
	});

	it("안드로이드 앱에서는 활동이 경로에서 바로 저장한다", async () => {
		tauri.on = true;
		const saveFrom = vi.fn();
		window.SandcastleFiles = { save: vi.fn(), saveFrom };
		const { commands, fileReadV1, fileSaveWrittenV1 } = engine();
		await saveWritten(commands, "out/1/a.zip", "a.zip", "application/zip");
		expect(saveFrom).toHaveBeenCalledWith("out/1/a.zip", "a.zip", "application/zip");
		expect(fileReadV1).not.toHaveBeenCalled();
		expect(fileSaveWrittenV1).not.toHaveBeenCalled();
	});

	it("원격에서 저장 위치를 고를 수 있으면 조각을 모으지 않고 하나씩 써 넣는다", async () => {
		tauri.on = true;
		const written: string[] = [];
		const close = vi.fn(async () => {});
		const showSaveFilePicker = vi.fn(async () => ({ createWritable: async () => ({ write: async (bytes: Uint8Array) => void written.push(new TextDecoder().decode(bytes)), close, abort: vi.fn(async () => {}) }) }));
		Object.assign(window, { showSaveFilePicker });
		const createObjectURL = vi.fn();
		vi.stubGlobal("URL", class extends URL { static createObjectURL = createObjectURL; });
		const { commands, fileSaveWrittenV1 } = engine();
		await saveWritten(commands, "opaque-1", "a.zip", "application/zip", true);
		expect(showSaveFilePicker).toHaveBeenCalledWith({ suggestedName: "a.zip" });
		expect(written).toEqual(["AAAA", "BBBB", "CCCC"]);
		expect(close).toHaveBeenCalledTimes(1);
		expect(fileSaveWrittenV1).not.toHaveBeenCalled();
		expect(createObjectURL).not.toHaveBeenCalled();
	});

	it("고르기를 그만두면 아무것도 읽지 않는다", async () => {
		Object.assign(window, { showSaveFilePicker: vi.fn(async () => Promise.reject(new DOMException("no", "AbortError"))) });
		const { commands, fileReadV1 } = engine();
		await saveWritten(commands, "opaque-1", "a.zip", "application/zip", true);
		expect(fileReadV1).not.toHaveBeenCalled();
	});

	it("고를 수 없는 브라우저는 한도를 넘는 파일을 메모리에 모으지 않고 알린다", async () => {
		const { commands } = engine();
		await expect(saveWritten(commands, "opaque-1", "big.scbackup", "application/octet-stream", true, { maxBlobBytes: 8 })).rejects.toThrow(/FILE_TOO_LARGE/);
	});

	it("한도 안이면 브라우저 내려받기로 넘긴다", async () => {
		const saved: Blob[] = [];
		vi.stubGlobal("URL", class extends URL { static createObjectURL = (blob: Blob) => (saved.push(blob), "blob:x"); static revokeObjectURL = () => {}; });
		const click = vi.spyOn(HTMLAnchorElement.prototype, "click").mockImplementation(() => {});
		const { commands } = engine();
		await saveWritten(commands, "opaque-1", "a.zip", "application/zip", true);
		expect(saved).toHaveLength(1);
		expect(await saved[0].text()).toBe("AAAABBBBCCCC");
		expect(click).toHaveBeenCalled();
		click.mockRestore();
	});
});
