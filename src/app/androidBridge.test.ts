import { afterEach, expect, it, vi } from "vitest";
import { installAndroidBridge } from "./androidBridge";

afterEach(() => {
	delete window.SandcastleMainBridge;
	delete window.SandcastleNotify;
	delete window.SandcastleFiles;
	delete window.SandcastleBars;
});

it("disables the native API without an origin-bound listener", () => {
	installAndroidBridge();
	expect(window.SandcastleNotify).toBeUndefined();
	expect(window.SandcastleFiles).toBeUndefined();
});

it("matches notification replies once by request ID and forwards native actions", async () => {
	const postMessage = vi.fn();
	window.SandcastleMainBridge = { postMessage, onmessage: null };
	installAndroidBridge();
	const first = window.SandcastleNotify!.take();
	const second = window.SandcastleNotify!.take();
	const reply = (id: string, payload: string | null) => window.SandcastleMainBridge!.onmessage!(new MessageEvent("message", { data: JSON.stringify({ id, payload }) }));
	reply("2", null);
	reply("2", "ignored");
	reply("1", "story");
	expect(await Promise.all([first, second])).toEqual(["story", null]);
	window.SandcastleBars!.setDark(true);
	window.SandcastleFiles!.save("test", "text/plain", "YQ==");
	window.SandcastleFiles!.saveFrom!("file", "test", "text/plain");
	expect(postMessage.mock.calls.map(([raw]) => JSON.parse(raw).kind)).toEqual(["notify.take", "notify.take", "bars.dark", "files.save", "files.saveFrom"]);
});
