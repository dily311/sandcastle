import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { watchBurst } from "./burst";

const settle = async () => {
	for (let i = 0; i < 3; i++) await Promise.resolve();
};

describe("watchBurst", () => {
	let root: HTMLElement;
	let picture: HTMLElement;
	beforeEach(() => {
		vi.useFakeTimers();
		vi.spyOn(window, "matchMedia").mockReturnValue({ matches: false } as MediaQueryList);
		root = document.createElement("div");
		root.dataset.theme = "butter";
		picture = document.createElement("figure");
		picture.dataset.art = "chapter";
		picture.getBoundingClientRect = () => ({ top: 0, left: 0, right: 100, bottom: 100, width: 100, height: 100 }) as DOMRect;
		picture.checkVisibility = () => true;
		root.append(picture);
		document.body.append(root);
	});
	afterEach(() => {
		root.remove();
		vi.useRealTimers();
		vi.restoreAllMocks();
	});

	it("keeps no timer while the page wears another theme", async () => {
		const stop = watchBurst(root);
		expect(vi.getTimerCount()).toBe(0);
		root.dataset.theme = "terminal-like";
		await settle();
		expect(vi.getTimerCount()).toBe(0);
		stop();
	});

	it("does not count a preview card inside a page of another theme", async () => {
		const card = document.createElement("div");
		card.dataset.theme = "terminal";
		root.append(card);
		const stop = watchBurst(root);
		await settle();
		expect(vi.getTimerCount()).toBe(0);
		stop();
	});

	it("starts with the terminal theme and clears every timer when the theme changes or it is stopped", async () => {
		const stop = watchBurst(root);
		root.dataset.theme = "terminal";
		await settle();
		expect(vi.getTimerCount()).toBe(1);
		vi.advanceTimersByTime(2600);
		expect(picture.dataset.burst).toMatch(/^[123]$/);
		expect(vi.getTimerCount()).toBe(2);

		root.dataset.theme = "butter";
		await settle();
		expect(vi.getTimerCount()).toBe(0);
		expect(picture.dataset.burst).toBeUndefined();

		root.dataset.theme = "terminal";
		await settle();
		vi.advanceTimersByTime(2600);
		expect(vi.getTimerCount()).toBe(2);
		stop();
		expect(vi.getTimerCount()).toBe(0);
		expect(picture.dataset.burst).toBeUndefined();
		root.dataset.theme = "butter";
		root.dataset.theme = "terminal";
		await settle();
		expect(vi.getTimerCount()).toBe(0);
	});
});
