import { cleanup, fireEvent, render, screen, waitFor } from "@testing-library/svelte";
import { afterEach, beforeEach, expect, it } from "vitest";
import type { TaskRecordV1_Serialize as Task } from "$/lib/bindings";
import { createMockTransport, fixtures } from "$/lib/ipc/mockTransport";
import { setNarrow } from "../../vitest.setup";
import App from "./App.svelte";

beforeEach(() => {
	history.replaceState(null, "", "#/");
	localStorage.clear();
	setNarrow(false);
});
afterEach(cleanup);

it("places notification position immediately below external media and still saves it", async () => {
	const transport = createMockTransport({ snapshot: { ...fixtures.snapshot, tasks: [], activeProgress: [] } });
	await transport.commands.appSettingsSetV1({ language: "en" });
	render(App, { transport });
	await fireEvent.click(await screen.findByRole("button", { name: "Settings" }, { timeout: 12000 }));
	await fireEvent.click(await screen.findByRole("link", { name: "Theme" }, { timeout: 12000 }));
	const setting = await screen.findByRole("combobox", { name: "Where messages appear" }, { timeout: 12000 });
	const external = screen.getByRole("switch", { name: /external/i });
	expect(external.closest(".row")?.nextElementSibling).toBe(setting.closest(".row"));
	await fireEvent.change(setting, { target: { value: "top_right" } });
	await waitFor(async () => expect((await transport.commands.appSettingsGetV1()).noticePlace).toBe("top_right"));
});

const task = (id: string, status: Task["status"], taskType: string): Task => ({
	...fixtures.snapshot.tasks[0], id, status, taskType, version: "1", activeAttemptId: null,
	scopeKey: "secret-story-content", resultText: "secret-result-content", attempts: [],
});

it.each([false, true])("shows active task types and counts without private content on desktop/mobile (%s)", async narrow => {
	setNarrow(narrow);
	const transport = createMockTransport({ snapshot: { ...fixtures.snapshot, tasks: [
		task("task-1", "running", "generate_v1"), task("task-2", "pending", "memory_extract_v1"), task("task-3", "completed", "sync_run_v1"),
	], activeProgress: [] } });
	await transport.commands.appSettingsSetV1({ language: "en" });
	render(App, { transport });
	const status = await screen.findByRole("status", { name: "Current tasks" });
	expect(status).toHaveTextContent("Generating reply");
	expect(status).toHaveTextContent("Running 1");
	expect(status).toHaveTextContent("Waiting 1");
	expect(status).not.toHaveTextContent(/secret|sync|task-1/);
	await transport.commands.taskCancelV1("task-1", "1");
	await waitFor(() => expect(status).toHaveTextContent("Gathering memories"));
	const next = (await transport.commands.taskSnapshotV1()).tasks.find(t => t.id === "task-2")!;
	await transport.commands.taskCancelV1(next.id, next.version);
	await waitFor(() => expect(screen.queryByRole("status", { name: "Current tasks" })).toBeNull());
});
