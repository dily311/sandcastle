import { afterEach, expect, it, vi } from "vitest";
import { observeViewport } from "./viewport";

afterEach(() => vi.unstubAllGlobals());

it("shares an observer, releases first and schedules visible elements before the margin", () => {
	const calls: string[] = [];
	let deliver!: (entries: Partial<IntersectionObserverEntry>[]) => void;
	const unobserve = vi.fn();
	let count = 0;
	vi.stubGlobal("IntersectionObserver", class {
		constructor(callback: typeof deliver) { count++; deliver = callback; }
		observe() {}
		unobserve = unobserve;
	});
	const entries = [innerHeight + 10, 0, innerHeight / 2, -300].map((top, i) => ({
		target: document.createElement("span"),
		boundingClientRect: new DOMRect(innerWidth / 2, top, 10, 10),
		isIntersecting: i !== 3,
	}));
	const stop = entries.map(({ target }, i) => observeViewport(target, state => calls.push(i + (state.near ? state.priority : "out"))));
	expect(count).toBe(1);
	expect(calls).toHaveLength(0);
	deliver(entries);
	expect(calls).toEqual(["3out", "2high", "1high", "0normal"]);
	stop.forEach(remove => remove());
	deliver(entries);
	expect(unobserve).toHaveBeenCalledTimes(4);
	expect(calls).toHaveLength(4);
});
