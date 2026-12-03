import { describe, expect, it } from "vitest";
import { silentSend } from "./silentSend.svelte";

describe("몰래 보내기 단축키 (5-L-3)", () => {
	it("마지막으로 등록·초점된 입력칸을 부르고, 빠지면 앞의 것", () => {
		const calls: string[] = [];
		const a = () => calls.push("a");
		const b = () => calls.push("b");
		const offA = silentSend.register(a);
		const offB = silentSend.register(b);
		silentSend.run();
		silentSend.register(a); // a에 초점
		silentSend.run();
		offA();
		silentSend.run();
		offB();
		expect(silentSend.available).toBe(false);
		silentSend.run();
		expect(calls).toEqual(["b", "a", "b"]);
	});
});
