import { afterEach, describe, expect, it, vi } from "vitest";
import { announce, announcer } from "./announce.svelte";

describe("화면 읽기 알림 (5-C-3-5)", () => {
	afterEach(() => vi.useRealTimers());

	it("한 번 알리고, 같은 글도 비웠다가 다시 넣어 또 읽게", () => {
		vi.useFakeTimers();
		announce("엘리안의 응답이 도착함");
		expect(announcer.text).toBe("");
		vi.advanceTimersByTime(60);
		expect(announcer.text).toBe("엘리안의 응답이 도착함");
		announce("엘리안의 응답이 도착함");
		expect(announcer.text).toBe("");
		vi.advanceTimersByTime(60);
		expect(announcer.text).toBe("엘리안의 응답이 도착함");
	});
});
