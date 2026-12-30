import { flushSync } from "svelte";
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import { createTyping } from "./typing.svelte";

beforeEach(() => {
	vi.useFakeTimers();
	vi.stubGlobal("matchMedia", () => ({ matches: false }));
});
afterEach(() => {
	vi.useRealTimers();
	vi.unstubAllGlobals();
});

it("늘어난 줄은 이어서 치고, 다른 줄은 처음부터 친다", () => {
	let text = $state("안녕");
	let typing!: ReturnType<typeof createTyping>;
	const stop = $effect.root(() => void (typing = createTyping(() => text)));
	const set = (next: string) => ((text = next), flushSync());
	flushSync();
	expect([typing.shown, typing.done]).toEqual(["", false]);
	vi.advanceTimersByTime(1000);
	expect([typing.shown, typing.done]).toEqual(["안녕", true]);
	set("안녕, 유나야.");
	expect([typing.shown, typing.done]).toEqual(["안녕", false]);
	typing.finish();
	expect(typing.shown).toBe("안녕, 유나야.");
	set("다른 말.");
	expect(typing.shown).toBe("");
	vi.advanceTimersByTime(1000);
	expect(typing.done).toBe(true);
	stop();
});
