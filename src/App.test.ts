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
});
