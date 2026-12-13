import { describe, expect, it } from "vitest";
import type { Block } from "$features/character/format";
import { STICKER_SIZE, TEMPLATE_KEY, cardBox, clampStickerPos, cleanEmoji, defaultStickerPos, stickerGroups, stickerId, stickerLabel } from "./sticker";

const pinned = (key: string, text: string): Block => ({ kind: "html", code: `<div data-sc-pin="${key}">${text}</div>` });

describe("상태창 스티커", () => {
	it("출처마다 스티커 하나, 같은 출처의 블록은 한 스티커에 모은다 (나온 순서대로)", () => {
		const tpl: Block = { kind: "html", code: "<div>틀</div>" };
		const groups = stickerGroups([tpl, pinned("status:r1", "a"), pinned("status", "b"), pinned("status:r1", "c")]);
		expect(groups.map((g) => g.key)).toEqual([TEMPLATE_KEY, "status:r1", "status"]);
		expect(groups[1].blocks).toHaveLength(2);
	});

	it("상태창이 없으면 빈 스티커도 만들지 않는다", () => {
		expect(stickerGroups([])).toEqual([]);
	});

	it("고정한 출처는 결과가 없어도 자리를 유지하고 결과가 생겨도 중복되지 않는다", () => {
		const selected = new Set(["status:r2", "status:r1"]);
		expect(stickerGroups([], selected)).toEqual([{ key: "status:r2", blocks: [] }, { key: "status:r1", blocks: [] }]);
		const block = pinned("status:r1", "HP");
		expect(stickerGroups([block], selected)[1]).toEqual({ key: "status:r1", blocks: [block] });
		selected.delete("status:r2");
		expect(stickerGroups([], selected)).toEqual([{ key: "status:r1", blocks: [] }]);
	});

	it("저장 키는 캐릭터마다 따로", () => {
		expect(stickerId("c1", "status")).not.toBe(stickerId("c2", "status"));
	});

	it("이모지 칸: 공백은 비움, 글자 4개까지 (합친 이모지는 한 글자)", () => {
		expect(cleanEmoji("   ")).toBeNull();
		expect(cleanEmoji(" 🐰 ")).toBe("🐰");
		expect(cleanEmoji("👩‍👩‍👧‍👦abcdef")).toBe("👩‍👩‍👧‍👦abc");
	});

	it("이름: 틀·기본 표시는 고정 이름, 정규식은 그 이름, 모르는 출처는 표시 값 뒷부분", () => {
		const fb = { status: "상태", template: "틀" };
		expect(stickerLabel(TEMPLATE_KEY, {}, fb)).toBe("틀");
		expect(stickerLabel("status", {}, fb)).toBe("상태");
		expect(stickerLabel("status:r1", { "status:r1": "HP 창" }, fb)).toBe("HP 창");
		expect(stickerLabel("status:이름", {}, fb)).toBe("이름");
	});

	it("처음 자리는 오른쪽 끝에 차례로, 저장한 자리가 화면 밖이면 안으로", () => {
		const a = defaultStickerPos(0, 400, 800);
		const b = defaultStickerPos(1, 400, 800);
		expect(a.x).toBe(b.x);
		expect(b.y).toBeGreaterThan(a.y);
		expect(a.x + STICKER_SIZE).toBeLessThanOrEqual(400);
		const c = clampStickerPos({ x: 2000, y: -50 }, 400, 800);
		expect(c.x + STICKER_SIZE).toBeLessThanOrEqual(400);
		expect(c.y).toBeGreaterThanOrEqual(0);
	});

	it("펼친 카드: 아래 자리가 넉넉하면 스티커 아래, 화면 아래쪽이면 스티커 위에 붙고, 폭은 화면 안으로", () => {
		const below = cardBox({ x: 300, y: 50 }, 320, 400, 800);
		expect(below.top).toBe(50 + STICKER_SIZE + 8);
		expect(below.bottom).toBeNull();
		expect(below.x + below.w).toBeLessThanOrEqual(400 - 8);
		const above = cardBox({ x: 10, y: 700 }, 320, 400, 800);
		expect(above.top).toBeNull();
		expect(above.bottom).toBe(800 - 700 + 8);
		expect(above.maxH).toBe(700 - 16);
		expect(cardBox({ x: 0, y: 0 }, 600, 360, 800).w).toBe(360 - 16);
	});
});
