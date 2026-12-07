import { beforeEach, describe, expect, it, vi } from "vitest";

const { chooseAction, checkSillytavernConflicts, checkCharacterPackConflicts, checkGameImportConflicts } = vi.hoisted(() => ({
	chooseAction: vi.fn(),
	checkSillytavernConflicts: vi.fn(),
	checkCharacterPackConflicts: vi.fn(),
	checkGameImportConflicts: vi.fn(),
}));

vi.mock("$shared/stores/confirm.svelte", () => ({
	chooseAction: (...args: unknown[]) => chooseAction(...args),
}));

vi.mock("$shared/ipc/client", () => ({
	call: <T>(p: Promise<T>) => p,
	commands: {
		checkSillytavernConflicts: (...args: unknown[]) => checkSillytavernConflicts(...args),
		checkCharacterPackConflicts: (...args: unknown[]) => checkCharacterPackConflicts(...args),
		checkGameImportConflicts: (...args: unknown[]) => checkGameImportConflicts(...args),
	},
}));

import { ImportConflictBatch, resolveCharacterPackConflict, resolveGameConflict, resolveImportConflict, resolveSillyTavernConflict } from "./importConflict";

beforeEach(() => {
	chooseAction.mockReset();
	checkSillytavernConflicts.mockReset();
	checkCharacterPackConflicts.mockReset();
	checkGameImportConflicts.mockReset();
});

describe("resolveImportConflict", () => {
	it("충돌 이름이 없으면 묻지 않고 keep을 돌려준다", async () => {
		const res = await resolveImportConflict({ kind: "character", names: [] });
		expect(res).toBe("keep");
		expect(chooseAction).not.toHaveBeenCalled();
	});

	it("단일 파일 충돌에서 덮어쓰기·새로 추가·취소(skip)를 처리한다", async () => {
		chooseAction.mockResolvedValueOnce({ action: "overwrite", checked: false });
		expect(await resolveImportConflict({ kind: "preset", names: ["MyPreset"] })).toBe("overwrite");
		expect(chooseAction).toHaveBeenCalledWith(
			expect.objectContaining({
				hideCancel: false,
				checkbox: undefined,
			}),
		);

		chooseAction.mockResolvedValueOnce({ action: "keep", checked: false });
		expect(await resolveImportConflict({ kind: "worldInfo", names: ["MyBook"] })).toBe("keep");

		chooseAction.mockResolvedValueOnce(null);
		expect(await resolveImportConflict({ kind: "character", names: ["Aria"] })).toBe("skip");
	});

	it("여러 파일 배치에서 '남은 충돌에도 같은 선택 적용'을 체크하면 다음 충돌을 묻지 않는다", async () => {
		const batch = new ImportConflictBatch(3);
		chooseAction.mockResolvedValueOnce({ action: "overwrite", checked: true });

		expect(await resolveImportConflict({ kind: "preset", names: ["A"], batch, remaining: 2 })).toBe("overwrite");
		expect(chooseAction).toHaveBeenCalledTimes(1);
		expect(chooseAction).toHaveBeenCalledWith(
			expect.objectContaining({
				hideCancel: true,
				checkbox: expect.objectContaining({ checked: false }),
			}),
		);

		expect(await resolveImportConflict({ kind: "preset", names: ["B"], batch, remaining: 1 })).toBe("overwrite");
		expect(await resolveImportConflict({ kind: "preset", names: ["C"], batch, remaining: 0 })).toBe("overwrite");
		expect(chooseAction).toHaveBeenCalledTimes(1);
	});
});

describe("resolveSillyTavernConflict / Pack / Game", () => {
	it("SillyTavern 충돌 검사 결과를 ImportConflictMode로 바꾼다", async () => {
		checkSillytavernConflicts.mockResolvedValueOnce({ kind: "worldInfo", conflictingNames: ["Fantasy"] });
		chooseAction.mockResolvedValueOnce({ action: "overwrite", checked: false });
		expect(await resolveSillyTavernConflict("fantasy.json")).toBe("overwrite");

		checkSillytavernConflicts.mockResolvedValueOnce({ kind: "worldInfo", conflictingNames: [] });
		expect(await resolveSillyTavernConflict("new.json")).toBe("keepBoth");

		checkSillytavernConflicts.mockResolvedValueOnce({ kind: "character", conflictingNames: ["Aria"] });
		chooseAction.mockResolvedValueOnce(null);
		expect(await resolveSillyTavernConflict("aria.png")).toBeNull();
	});

	it("캐릭터 팩 충돌 검사를 처리한다", async () => {
		checkCharacterPackConflicts.mockResolvedValueOnce({ characters: ["Seraphina"], books: ["World"] });
		chooseAction.mockResolvedValueOnce({ action: "overwrite", checked: false });
		expect(await resolveCharacterPackConflict("pack.zip")).toBe("overwrite");
	});

	it("게임 패키지 충돌 검사를 처리한다", async () => {
		checkGameImportConflicts.mockResolvedValueOnce({ title: "Dungeon", existingId: "g-1" });
		chooseAction.mockResolvedValueOnce({ action: "overwrite", checked: false });
		expect(await resolveGameConflict("dungeon.tgame")).toEqual({ mode: "overwrite", existingId: "g-1" });
	});
});
