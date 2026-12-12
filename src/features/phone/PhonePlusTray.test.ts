import { cleanup, fireEvent, render, screen } from "@testing-library/svelte";
import { afterEach, expect, it, vi } from "vitest";
import PhonePlusTray from "./PhonePlusTray.svelte";

vi.mock("$features/ghost/ghost.svelte", () => ({ ghost: {} }));
vi.mock("$shared/stores/plugins.svelte", () => ({ plugins: { on: () => false } }));
vi.mock("./phone.svelte", () => ({ phone: { isCharacterPhone: false } }));
vi.mock("@lucide/svelte", () => {
	const icon = () => {};
	return { Banknote: icon, Eye: icon, EyeOff: icon, Gift: icon, ImagePlus: icon, MessageCirclePlus: icon, Smile: icon, UserRoundPen: icon };
});

afterEach(cleanup);

function tray(ongift?: () => void) {
	const onclose = vi.fn();
	const onopensticker = vi.fn();
	const noop = () => {};
	render(PhonePlusTray, {
		convId: "room", busy: false, impersonating: false, silent: false, draft: "",
		onclose, onopensticker, ongift, onpickimages: noop, ontoggleimpersonate: noop,
		onnudge: noop, onopentransfer: noop, ontogglesilent: noop, onopenqr: noop,
		onghostpress: noop, onghostundo: noop, onpeek: noop,
	});
	return { onclose, onopensticker };
}

it("선물은 서랍을 닫고 팩 선택을 열며 이모티콘 전송과 구분된다", async () => {
	const gift = vi.fn();
	const { onclose, onopensticker } = tray(gift);
	await fireEvent.click(screen.getByRole("button", { name: "이모티콘 선물" }));
	expect(gift).toHaveBeenCalledOnce();
	expect(onclose).toHaveBeenCalledBefore(gift);
	expect(onopensticker).not.toHaveBeenCalled();
});

it("선물 대상이 없을 때도 기존 이모티콘 전송은 가능하다", async () => {
	const { onopensticker } = tray();
	expect(screen.queryByRole("button", { name: "이모티콘 선물" })).toBeNull();
	await fireEvent.click(screen.getByRole("button", { name: "이모티콘" }));
	expect(onopensticker).toHaveBeenCalledOnce();
});
