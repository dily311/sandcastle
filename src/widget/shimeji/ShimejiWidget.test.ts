import { cleanup, fireEvent, render, screen, waitFor } from "@testing-library/svelte";
import { afterEach, expect, it, vi } from "vitest";
import ShimejiWidget from "./ShimejiWidget.svelte";

const mock = vi.hoisted(() => ({ side: null as "left" | "right" | "overlay" | null, x: 1200, reduced: true, action: vi.fn() }));
function layout() {
	const sprite = { left: mock.x, top: 700, width: 160, height: 160 };
	return { width: 1600, height: 900, sprite, menu: mock.side === "overlay" ? sprite : mock.side ? { left: mock.x - 180, top: 680, width: 176, height: 184 } : null, menuSide: mock.side };
}
const reply = (handled = true, turned = false) => ({ handled, turned, layout: layout() });
vi.mock("$/lib/bindings", () => ({
	commands: {
		shimejiWidgetStateV1: async () => ({ language: "en", hasEnvelope: false, reducedMotion: mock.reduced, revision: 1, scale: 0.75, hidden: false, menuSide: mock.side, layout: layout(), sprites: {} }),
		shimejiWidgetActionV1: mock.action,
	},
}));
vi.mock("./playback", () => ({ Playback: class { async load() {} draw() { return false; } close() {} } }));

afterEach(() => { cleanup(); mock.action.mockClear(); mock.side = null; mock.x = 1200; mock.reduced = true; vi.useRealTimers(); vi.restoreAllMocks(); });
it("opens a side menu and dismisses it by clicking the sprite, repeating right-click, Escape or close", async () => {
	mock.action.mockImplementation(async (action: { kind: string }) => {
		if (action.kind === "openMenu") mock.side = "left";
		if (action.kind === "closeMenu") mock.side = null;
		return reply();
	});
	render(ShimejiWidget);
	const sprite = await screen.findByRole("button", { name: "Desktop companion" });
	const open = async () => {
		await fireEvent.contextMenu(sprite);
		const menu = await screen.findByRole("group", { name: "Desktop companion menu" });
		expect(menu).toHaveAttribute("data-side", "left");
		expect(document.querySelector<HTMLElement>(".companion")?.style.left).toBe("75%");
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
			if (failClose) { failClose = false; return reply(false); }
			mock.side = null;
		}
		return reply();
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
it("moves the sprite within the same work-area host when native Step returns a new layout", async () => {
	mock.reduced = false;
	vi.spyOn(window, "matchMedia").mockImplementation(query => ({ media: query, matches: false, addEventListener: () => {}, removeEventListener: () => {} }) as unknown as MediaQueryList);
	vi.useFakeTimers();
	mock.action.mockImplementation(async (action: { kind: string; delta?: number }) => {
		if (action.kind === "step") mock.x += Math.round(action.delta ?? 0);
		return reply();
	});
	render(ShimejiWidget);
	await vi.advanceTimersByTimeAsync(300);
	expect(mock.action.mock.calls.some(([action]) => action.kind === "step")).toBe(true);
	expect(document.querySelector<HTMLElement>(".companion")?.style.left).not.toBe("75%");
	expect(document.querySelector<HTMLElement>(".companion")?.style.width).toBe("10%");
});

it("reduced-motion setting never sends automatic Step actions", async () => {
	vi.useFakeTimers();
	mock.action.mockImplementation(async () => reply());
	render(ShimejiWidget);
	await vi.advanceTimersByTimeAsync(2000);
	expect(mock.action.mock.calls.some(([action]) => action.kind === "step")).toBe(false);
});