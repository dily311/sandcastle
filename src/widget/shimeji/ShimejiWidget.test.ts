import { cleanup, fireEvent, render, screen, waitFor } from "@testing-library/svelte";
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import type { ShimejiMotionV1, ShimejiWidgetActionV1 as Action } from "$/lib/bindings";
import ShimejiWidget from "./ShimejiWidget.svelte";

const mock = vi.hoisted(() => ({
	side: null as "left" | "right" | "overlay" | null, x: 1200, reduced: true,
	motion: "grounded" as ShimejiMotionV1, perched: false, seq: 0, revision: 1,
	action: vi.fn(), state: vi.fn(), load: vi.fn(), draw: vi.fn(), close: vi.fn(),
}));
function layout() {
	const sprite = { left: mock.x, top: 700, width: 160, height: 160 };
	return { width: 1600, height: 900, sprite, menu: mock.side === "overlay" ? sprite : mock.side ? { left: mock.x - 180, top: 680, width: 176, height: 184 } : null, menuSide: mock.side };
}
const physics = () => ({ motion: mock.motion, perched: mock.perched, layoutSeq: mock.seq });
const reply = (handled = true, turned = false) => ({ handled, turned, layout: layout(), physics: physics() });
const view = () => ({
	language: "en", hasEnvelope: false, reducedMotion: mock.reduced, revision: mock.revision, scale: 0.75,
	hidden: false, menuSide: mock.side, layout: layout(), physics: physics(), sprites: {},
});
vi.mock("$/lib/bindings", () => ({ commands: { shimejiWidgetStateV1: mock.state, shimejiWidgetActionV1: mock.action } }));
vi.mock("./playback", () => ({ Playback: class { load = mock.load; draw = mock.draw; close = mock.close; } }));

const kinds = () => mock.action.mock.calls.map(([action]) => action.kind);
const advance = (ms = 0) => vi.advanceTimersByTimeAsync(ms);
function deferred<T>() {
	let resolve!: (value: T) => void;
	const promise = new Promise<T>(done => { resolve = done; });
	return { promise, resolve };
}
beforeEach(() => {
	Object.assign(mock, { side: null, x: 1200, reduced: true, seq: 0, motion: "grounded", perched: false, revision: 1 });
	mock.state.mockReset().mockImplementation(async () => view());
	mock.load.mockReset().mockResolvedValue({ usable: 1, failed: 0, degraded: false });
	mock.draw.mockReset().mockReturnValue(false);
	mock.close.mockReset();
	mock.action.mockReset().mockImplementation(async (action: Action) => {
		if (action.kind === "tick" && action.intent !== "rest") {
			mock.x += action.intent === "left" ? -2 : 2;
			mock.seq++;
		}
		if (action.kind === "openMenu") mock.side = "left";
		if (action.kind === "closeMenu") mock.side = null;
		return reply();
	});
});
afterEach(() => { cleanup(); vi.useRealTimers(); vi.restoreAllMocks(); });
it("opens a side menu and dismisses it by clicking the sprite, repeating right-click, Escape or close", async () => {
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

it("walks despite the OS preference and follows horizontal tick layouts without reloading", async () => {
	vi.useFakeTimers();
	expect(window.matchMedia("(prefers-reduced-motion: reduce)").matches).toBe(true);
	mock.reduced = false;
	render(ShimejiWidget);
	await advance(2100);
	expect(mock.action).toHaveBeenCalledWith({ kind: "tick", intent: "left" });
	expect(mock.seq).toBeGreaterThan(40);
	expect(document.querySelector<HTMLElement>(".companion")?.style.left).not.toBe("75%");
	expect(document.querySelector<HTMLElement>(".companion")?.style.width).toBe("10%");
	expect(mock.load).toHaveBeenCalledOnce();
});

it.each([true, false])("uses only rest ticks in reduced motion, perched=%s", async perched => {
	vi.useFakeTimers();
	mock.perched = perched;
	render(ShimejiWidget);
	await advance(999);
	expect(mock.action).toHaveBeenCalledTimes(perched ? 4 : 2);
	for (const [action] of mock.action.mock.calls) expect(action).toEqual({ kind: "tick", intent: "rest" });
	expect(mock.draw.mock.calls[0][1]).toBe("sit");
});

it("retries a failed first load on the same revision and stops after success", async () => {
	vi.useFakeTimers();
	mock.load.mockResolvedValueOnce({ usable: 0, failed: 1, degraded: true });
	render(ShimejiWidget);
	await advance(999);
	expect(mock.draw).not.toHaveBeenCalled();
	await advance(2100);
	expect(mock.load).toHaveBeenCalledTimes(2);
	expect(mock.close).toHaveBeenCalledOnce();
	expect(mock.draw).toHaveBeenCalled();
});

it("bounds retries and keeps the previous artwork alive until a replacement is usable", async () => {
	vi.useFakeTimers();
	render(ShimejiWidget);
	await advance();
	mock.revision++;
	mock.reduced = false;
	mock.load.mockResolvedValue({ usable: 0, failed: 1, degraded: true });
	await advance(5100);
	expect(mock.load).toHaveBeenCalledTimes(4);
	expect(mock.close).toHaveBeenCalledTimes(3);
	expect(mock.draw.mock.calls.at(-1)?.[1]).toBe("walk");
	mock.revision++;
	mock.load.mockResolvedValue({ usable: 1, failed: 0, degraded: false });
	await advance(1000);
	expect(mock.load).toHaveBeenCalledTimes(5);
	expect(mock.close).toHaveBeenCalledTimes(4);
});

it.each(["pointerup", "pointercancel", "lostpointercapture"])("orders rapid drag events and resumes only after %s completes", async event => {
	vi.useFakeTimers();
	vi.spyOn(Math, "random").mockReturnValue(0.5);
	mock.reduced = false;
	render(ShimejiWidget);
	await advance();
	const sprite = screen.getByRole("button", { name: "Desktop companion" });
	Object.defineProperty(sprite, "setPointerCapture", { value: vi.fn() });
	const start = deferred<void>(), finish = deferred<void>();
	mock.action.mockClear().mockImplementation(async ({ kind }: Action) => {
		if (kind === "dragStart") { await start.promise; mock.motion = "dragging"; }
		if (kind === "drop" || kind === "cancelDrag") { await finish.promise; mock.motion = "grounded"; }
		return reply();
	});
	const pointer = (type: string) => sprite.dispatchEvent(new PointerEvent(type, { bubbles: true, button: 0, pointerId: 8 }));
	pointer("pointerdown");
	for (let i = 0; i < 8; i++) pointer("pointermove");
	pointer(event);
	pointer("lostpointercapture");
	await advance(200);
	expect(kinds()).toEqual(["dragStart"]);
	start.resolve();
	await advance(200);
	const actions = ["dragStart", "dragMove", event === "pointerup" ? "drop" : "cancelDrag"];
	expect(kinds()).toEqual(actions);
	finish.resolve();
	await advance();
	expect(kinds()).toEqual([...actions, "tick"]);
	await advance(3500);
	expect(mock.action).toHaveBeenLastCalledWith({ kind: "tick", intent: "right" });
});

it("rejects a stale layout and falling state even when the refresh returns between ticks", async () => {
	vi.useFakeTimers();
	const old = view(), pending = deferred<ReturnType<typeof view>>();
	old.physics.motion = "falling";
	mock.action.mockImplementation(async () => { mock.seq = 4; mock.x = 800; return reply(); });
	render(ShimejiWidget);
	await advance(999);
	mock.state.mockReturnValueOnce(pending.promise);
	await advance(10);
	const count = mock.action.mock.calls.length;
	pending.resolve(old);
	await advance(100);
	expect(document.querySelector<HTMLElement>(".companion")?.style.left).toBe("50%");
	expect(mock.action).toHaveBeenCalledTimes(count);
	expect(mock.draw.mock.calls.at(-1)?.[1]).toBe("sit");
	expect(mock.load).toHaveBeenCalledOnce();
});

it("continues polling during sleep, falls at 42ms and rests on landing", async () => {
	vi.useFakeTimers();
	vi.spyOn(Math, "random").mockReturnValue(0);
	mock.reduced = false;
	mock.perched = true;
	render(ShimejiWidget);
	await advance(7600);
	expect(mock.draw.mock.calls.at(-1)?.[1]).toBe("sleep");
	mock.motion = "falling";
	mock.seq++;
	await advance(166);
	expect(mock.action).toHaveBeenLastCalledWith({ kind: "tick", intent: "rest" });
	expect(mock.draw.mock.calls.at(-1)?.[1]).toBe("fall");
	const count = mock.draw.mock.calls.length;
	await advance(42);
	expect(mock.draw).toHaveBeenCalledTimes(count + 1);
	mock.motion = "grounded";
	await advance(42);
	expect(mock.draw.mock.calls.at(-1)?.[1]).toBe("sit");
});

it("suspends ticks while the menu stays open across refreshes", async () => {
	vi.useFakeTimers();
	mock.reduced = false;
	render(ShimejiWidget);
	await advance();
	await fireEvent.contextMenu(screen.getByRole("button", { name: "Desktop companion" }));
	await advance(2200);
	expect(kinds()).toEqual(["tick", "openMenu"]);
	await fireEvent.keyDown(window, { key: "Escape" });
	await advance(42);
	expect(kinds().slice(-3)).toEqual(["closeMenu", "tick", "tick"]);
});

it("keeps scheduling after IPC and canvas errors and animates resting frames at 42ms", async () => {
	vi.useFakeTimers();
	mock.action.mockRejectedValueOnce(Error());
	mock.draw.mockImplementationOnce(() => { throw Error(); }).mockReturnValue(true);
	render(ShimejiWidget);
	await advance(542);
	expect(mock.draw).toHaveBeenCalledTimes(3);
	expect(mock.action).toHaveBeenCalledTimes(3);
});
