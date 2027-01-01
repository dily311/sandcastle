import { cleanup, fireEvent, render, screen, waitFor } from "@testing-library/svelte";
import { afterEach, expect, it, vi } from "vitest";
import ShimejiWidget from "./ShimejiWidget.svelte";

const mock = vi.hoisted(() => ({ side: null as "left" | "right" | "overlay" | null, action: vi.fn() }));
vi.mock("$/lib/bindings", () => ({
	commands: {
		shimejiWidgetStateV1: async () => ({ language: "en", hasEnvelope: false, reducedMotion: true, revision: 1, scale: 0.75, hidden: false, menuSide: mock.side, sprites: {} }),
		shimejiWidgetActionV1: mock.action,
	},
}));
vi.mock("./playback", () => ({ Playback: class { async load() {} draw() { return false; } close() {} } }));

afterEach(() => { cleanup(); mock.action.mockClear(); mock.side = null; });
it("opens a side menu and dismisses it by clicking the sprite, repeating right-click, Escape or close", async () => {
	mock.action.mockImplementation(async (action: { kind: string }) => {
		if (action.kind === "openMenu") mock.side = "left";
		if (action.kind === "closeMenu") mock.side = null;
		return true;
	});
	render(ShimejiWidget);
	const sprite = await screen.findByRole("button", { name: "Desktop companion" });
	const open = async () => {
		await fireEvent.contextMenu(sprite);
		const menu = await screen.findByRole("group", { name: "Desktop companion menu" });
		expect(menu).toHaveAttribute("data-side", "left");
		return menu;
	};
	const closed = async () => waitFor(() => expect(screen.queryByRole("group", { name: "Desktop companion menu" })).toBeNull());
	await open();
	await fireEvent.pointerDown(sprite, { button: 0 });
	await closed();
	await open();
	await fireEvent.contextMenu(sprite);
	await closed();
	await open();
	await fireEvent.keyDown(window, { key: "Escape" });
	await closed();
	await open();
	await fireEvent.blur(window);
	await closed();
	await open();
	await fireEvent.click(screen.getByRole("button", { name: "Close menu" }));
	await closed();
	expect(mock.action.mock.calls.map(([action]) => action.kind).filter(k => k === "openMenu" || k === "closeMenu")).toEqual(["openMenu","closeMenu","openMenu","closeMenu","openMenu","closeMenu","openMenu","closeMenu","openMenu","closeMenu"]);
});
it("keeps the explicit close control at tiny monitor fallback and allows retry after a native close failure", async () => {
	let failClose = true;
	mock.action.mockImplementation(async (action: { kind: string }) => {
		if (action.kind === "openMenu") mock.side = "overlay";
		if (action.kind === "closeMenu") {
			if (failClose) { failClose = false; return false; }
			mock.side = null;
		}
		return true;
	});
	render(ShimejiWidget);
	await fireEvent.contextMenu(await screen.findByRole("button", { name: "Desktop companion" }));
	const menu = await screen.findByRole("group", { name: "Desktop companion menu" });
	expect(menu).toHaveAttribute("data-side", "overlay");
	await fireEvent.click(screen.getByRole("button", { name: "Close menu" }));
	await waitFor(() => expect(failClose).toBe(false));
	expect(screen.getByRole("group", { name: "Desktop companion menu" })).toBeInTheDocument();
	await fireEvent.click(screen.getByRole("button", { name: "Close menu" }));
	await waitFor(() => expect(screen.queryByRole("group", { name: "Desktop companion menu" })).toBeNull());
});