import { beforeEach, describe, expect, it, vi } from "vitest";

const listened = vi.hoisted(() => new Map<string, (event: { payload: unknown }) => void>());
vi.mock("@tauri-apps/api/event", () => ({
	listen: vi.fn(async (name: string, cb: (event: { payload: unknown }) => void) => {
		listened.set(name, cb);
		return () => listened.delete(name);
	}),
}));
vi.mock("@tauri-apps/api/window", () => ({ getCurrentWindow: () => ({}) }));

import { createTauriTransport } from "./transport";

beforeEach(() => listened.clear());

describe("createTauriTransport (P1-5)", () => {
	it("hears what remote devices changed on this host through link://story-event", async () => {
		const transport = createTauriTransport();
		const got: unknown[] = [];
		const stop = await transport.events.storyEvent!.listen(({ payload }) => got.push(payload));
		const payload = { kind: "storyChanged", visibilityEpoch: "4", restoreGeneration: "2" };
		listened.get("link://story-event")!({ payload });
		expect(got).toEqual([payload]);
		stop();
		expect(listened.has("link://story-event")).toBe(false);
	});
});
