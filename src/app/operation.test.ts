import { expect, it, vi } from "vitest";
import { operation } from "./operation";

it("한 확정의 중복 클릭과 전송 재시도는 같은 키를 쓴다", async () => {
	const send = vi.fn(async (key: string) => key);
	const same = ["branch", "room", "message"];
	const [a, b] = await Promise.all([operation(same, send), operation(same, send)]);
	expect(send).toHaveBeenCalledTimes(1);
	expect(a).toBe(b);
	expect(await operation(same, send)).not.toBe(a);
	let lost = "";
	await expect(operation(same, async key => {
		lost = key;
		throw new Error("channel closed");
	})).rejects.toThrow();
	expect(await operation(same, send)).toBe(lost);
	expect(await operation(["transition", "room", "message"], send)).not.toBe(lost);
});
