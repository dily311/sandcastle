import { cleanup, render, waitFor } from "@testing-library/svelte";
import { afterEach, expect, it, vi } from "vitest";
import ScriptFrame from "./ScriptFrame.svelte";

const { mockApp } = vi.hoisted(() => ({ mockApp: { settings: { externalMedia: false }, commands: { htmlScriptViewV1: vi.fn(async () => "http://htmlview.localhost/1") } } }));
vi.mock("$/app/state.svelte", () => ({ useApp: () => mockApp }));

afterEach(() => {
	cleanup();
	vi.restoreAllMocks();
	mockApp.commands.htmlScriptViewV1.mockClear();
	delete (window as { ipc?: object }).ipc;
});

it("프레임을 가려낼 수 없는 옛 Android에서는 스크립트를 열지 않는다", async () => {
	vi.spyOn(navigator, "userAgent", "get").mockReturnValue("Mozilla/5.0 (Linux; Android 9; wv) Chrome/70 Mobile");
	const onfail = vi.fn();
	(window as { ipc?: object }).ipc = { postMessage() {} };
	const old = render(ScriptFrame, { html: "<script>1</script>", title: "소개", onfail });
	await waitFor(() => expect(onfail).toHaveBeenCalled());
	expect(mockApp.commands.htmlScriptViewV1).not.toHaveBeenCalled();
	expect(old.container.querySelector("iframe")).toBeNull();

	(window as { ipc?: object }).ipc = { postMessage() {}, addEventListener() {} };
	const now = render(ScriptFrame, { html: "<script>1</script>", title: "소개", onfail: () => {} });
	await waitFor(() => expect(now.container.querySelector("iframe")).toHaveAttribute("sandbox", "allow-scripts"));
	expect(mockApp.commands.htmlScriptViewV1).toHaveBeenCalledWith(expect.stringContaining("<script>1</script>"), true);
});
