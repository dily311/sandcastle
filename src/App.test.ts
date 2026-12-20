import { cleanup, fireEvent, render, screen, waitFor } from "@testing-library/svelte";
import { afterEach, describe, expect, it, vi } from "vitest";
import { createMockTransport, fixtures } from "./lib/ipc/transport";
import App from "./App.svelte";

afterEach(cleanup);

describe("Phase 0 diagnostic task harness", () => {
	it("shows host telemetry, empty results and a cancellable fake task", async () => {
		const transport = createMockTransport();
		render(App, { transport, preview: true });
		expect(await screen.findByText("sess-0001")).toBeInTheDocument();
		expect(await screen.findByText('Result ""')).toBeInTheDocument();
		expect(screen.getByText(/#1 interrupted · may_have_dispatched · checkpoint 2/)).toHaveTextContent("partial stream");
		await fireEvent.input(screen.getByLabelText("Request ID"), { target: { value: "manual-hang" } });
		await fireEvent.click(screen.getByLabelText("Dispatch first"));
		await fireEvent.click(screen.getByRole("button", { name: "Hang (Cooperative)" }));
		expect(await screen.findByText("manual-hang")).toBeInTheDocument();
		expect(screen.getAllByText("Unresolved effect")).toHaveLength(2);
		await fireEvent.click(screen.getAllByRole("button", { name: "Cancel" })[0]);
		expect(await screen.findByText("cancelled")).toBeInTheDocument();
		expect(screen.getAllByText("Unresolved effect")).toHaveLength(2);
	});

	it("requires explicit acknowledgment before sending a risky resume", async () => {
		const transport = createMockTransport();
		const resume = vi.spyOn(transport.commands, "taskResumeV1");
		render(App, { transport });
		const button = await screen.findByRole("button", { name: "Resume" });
		expect(button).toBeDisabled();
		await fireEvent.click(screen.getByLabelText("Acknowledge unresolved external effect risk"));
		expect(button).toBeEnabled();
		await fireEvent.click(button);
		expect(resume).toHaveBeenCalledWith("task-interrupted-risky", "4", true);
		await waitFor(() => expect(screen.queryByRole("button", { name: "Resume" })).toBeNull());
		expect(screen.getByText(/#2 running/)).toBeInTheDocument();
	});

	it("launches eight distinct request IDs for a burst", async () => {
		const transport = createMockTransport();
		const submit = vi.spyOn(transport.commands, "taskSubmitV1");
		render(App, { transport });
		await screen.findByText("task-running-1");
		await fireEvent.click(screen.getByRole("button", { name: "Burst x8" }));
		expect(submit).toHaveBeenCalledTimes(8);
		expect(new Set(submit.mock.calls.map(([id]) => id)).size).toBe(8);
		expect(await screen.findByText(/11 tasks/)).toBeInTheDocument();
	});

	it.each(["degraded", "initializationFailed"] as const)("disables writes during %s and allows log refresh", async phase => {
		const transport = createMockTransport({
			health: fixtures.healthStates[phase],
			diag: { entries: [], logPath: "session.log", panicCount: 2 },
		});
		render(App, { transport });
		expect(await screen.findByText(phase)).toBeInTheDocument();
		expect(screen.getByText(/DB_ACTOR_LOST|DB_OPEN_FAILED/)).toBeInTheDocument();
		expect(screen.getByRole("button", { name: "Succeed" })).toBeDisabled();
		expect(screen.getByText(/session.log/)).toBeInTheDocument();
		expect(screen.getByText("Panics 2")).toBeInTheDocument();
		await transport.commands.diagReportFrontendErrorV1({ kind: "window.error", message: "still readable" });
		await fireEvent.click(screen.getByRole("button", { name: "Refresh diagnostics" }));
		expect(await screen.findByText(/still readable/)).toBeInTheDocument();
	});

	it("switches between Phase 1 diagnostic tabs and exercises smoke controls", async () => {
		const transport = createMockTransport();
		render(App, { transport, preview: true });
		expect(await screen.findByText("sess-0001")).toBeInTheDocument();

		// Story & CoW tab
		await fireEvent.click(screen.getByRole("tab", { name: "Story & CoW" }));
		expect(await screen.findByText(/Bookstore Saturday \(story-root\)/)).toBeInTheDocument();
		expect(await screen.findByText(/Let's meet at the bookstore at 3pm/)).toBeInTheDocument();

		// Memory tab with groupSecretFilter toggle
		await fireEvent.click(screen.getByRole("tab", { name: "Memory" }));
		expect(await screen.findByText(/Buy red scarf before 5pm/)).toBeInTheDocument();
		expect(screen.getByText(/surprise red scarf/)).toBeInTheDocument();

		await fireEvent.input(screen.getByLabelText("Memory viewer IDs"), { target: { value: "person-yuna, person-minji" } });
		await fireEvent.click(screen.getByLabelText("Group secret filter"));
		expect(await screen.findByText(/Suppressed by groupSecretFilter/)).toBeInTheDocument();
		expect(screen.queryByText(/surprise red scarf/)).toBeNull();
		expect(screen.getByText(/speakers: \[person-yuna, person-minji\]/)).toBeInTheDocument();

		// Provider & Budget tab with 4-bucket planner and S7-C error
		await fireEvent.click(screen.getByRole("tab", { name: "Provider & Budget" }));
		expect(await screen.findByText("prof-fake-default", { selector: "code" })).toBeInTheDocument();
		await fireEvent.click(screen.getByRole("button", { name: "Plan Context" }));
		expect((await screen.findAllByText("28672", { selector: "dd" })).length).toBeGreaterThanOrEqual(1);

		await fireEvent.input(screen.getByLabelText("maxContextTokens"), { target: { value: "2048" } });
		await fireEvent.input(screen.getByLabelText("maxOutputTokens"), { target: { value: "1024" } });
		await fireEvent.click(screen.getByRole("button", { name: "Plan Context" }));
		expect(await screen.findByText(/CONTEXT_LIMIT_EXCEEDED/)).toBeInTheDocument();
	});

	it("exercises Phase 2 Chat (Generate) tab, held drafts, cache diagnostics, and Vertex preset", async () => {
		const transport = createMockTransport();
		render(App, { transport, preview: true });
		expect(await screen.findByText("sess-0001")).toBeInTheDocument();

		// Provider tab: Vertex gemini-3.8-flash preset helper fills form and saves profile
		await fireEvent.click(screen.getByRole("tab", { name: "Provider & Budget" }));
		await fireEvent.click(screen.getByRole("button", { name: "Fill Vertex gemini-3.8-flash Preset" }));
		expect(screen.getByLabelText("Profile ID")).toHaveValue("prof-vertex-38flash");
		expect(screen.getByLabelText("Profile default model")).toHaveValue("gemini-3.8-flash");
		expect(screen.getByLabelText("Profile base URL")).toHaveValue("global");
		await fireEvent.click(screen.getByRole("button", { name: "Save Profile" }));
		expect(await screen.findByText("prof-vertex-38flash", { selector: "code" })).toBeInTheDocument();

		// Switch to Chat (Generate) tab
		await fireEvent.click(screen.getByRole("tab", { name: "Chat (Generate)" }));
		expect(await screen.findByText("draft-001", { selector: "code" })).toBeInTheDocument();
		expect(await screen.findByText("2400")).toBeInTheDocument();

		// Commit the seeded held draft
		await fireEvent.click(screen.getByRole("button", { name: "Commit Anyway" }));
		expect(await screen.findByText(/Committed held draft draft-001/)).toBeInTheDocument();

		// Run a fake generation and wait for streaming completion + outcome
		await fireEvent.input(screen.getByLabelText("User message body"), { target: { value: "Hello from UI test" } });
		await fireEvent.click(screen.getByRole("button", { name: "Generate" }));
		expect(await screen.findByText(/Committed event #/, {}, { timeout: 2000 })).toBeInTheDocument();
		expect(screen.getByLabelText("Streaming output")).toHaveTextContent("[fake-v1]");
	});
});
