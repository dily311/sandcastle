import { expect, it, vi } from "vitest";
import type { Message } from "./session.svelte";

const display = vi.hoisted(() => vi.fn(async (_id: string, messages: { content: string }[]) => messages.map((m) => m.content)));
vi.mock("$shared/ipc/client", () => ({ commands: { displayMessages: display }, call: (p: unknown) => p }));
vi.mock("$shared/ipc/events", () => ({ onEvent: vi.fn() }));
vi.mock("$shared/stores/aiTools.svelte", () => ({ afterReply: vi.fn() }));
vi.mock("./library.svelte", () => ({ library: {} }));
import { ChatSession } from "./session.svelte";

it("긴 대화에서 표시할 끝부분만 변환하고 위로 펼치면 범위를 넓힌다", async () => {
	const session = new ChatSession("room");
	session.messages = Array.from({ length: 2000 }, (_, i) => ({ id: String(i), role: "user", content: String(i), updatedAt: i }) as Message);
	await session.refreshDisplay("preset", 1920);
	expect(display.mock.calls[0][1]).toHaveLength(80);
	expect(session.display["1919"]).toBeUndefined();
	expect(session.display["1999"]).toBe("1999");
	await session.refreshDisplay("preset", 1920);
	expect(display).toHaveBeenCalledTimes(1);
	await session.refreshDisplay("preset", 1840);
	expect(display.mock.calls[1][1]).toHaveLength(160);
	expect(session.display["1919"]).toBe("1919");
});
