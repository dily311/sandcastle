import { expect, it, vi } from "vitest";
import type { Message } from "./session.svelte";

const display = vi.hoisted(() => vi.fn(async (_id: string, messages: { content: string }[]) => messages.map((m) => m.content)));
vi.mock("$shared/ipc/client", () => ({ commands: { displayMessages: display }, call: (p: unknown) => p }));
vi.mock("$shared/ipc/events", () => ({ onEvent: vi.fn() }));
vi.mock("$shared/stores/aiTools.svelte", () => ({ afterReply: vi.fn() }));
const flags = vi.hoisted(() => ({ slash: false }));
vi.mock("$shared/stores/plugins.svelte", () => ({ plugins: { on: () => flags.slash } }));
vi.mock("./library.svelte", () => ({ library: { conversation: () => undefined } }));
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

it("슬래시 옵션을 바꿔도 원문은 유지하고 표시 결과만 바꾼다", async () => {
	const session = new ChatSession("room");
	const content = "value <% /add 2 3 %>";
	session.messages = [{ id: "1", content, role: "assistant", updatedAt: 0 } as Message];
	flags.slash = true;
	await session.refreshDisplay();
	expect(session.display["1"]).toBe("value 5");
	expect(session.messages[0].content).toBe(content);
	flags.slash = false;
	await session.refreshDisplay();
	expect(session.display["1"]).toBe(content);
});
