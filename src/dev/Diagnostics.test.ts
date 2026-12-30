import { cleanup, fireEvent, render, screen, waitFor } from "@testing-library/svelte";
import { afterEach, describe, expect, it, vi } from "vitest";
import { createMockTransport, fixtures } from "$/lib/ipc/mockTransport";
import Diagnostics from "./Diagnostics.svelte";

afterEach(cleanup);

describe("Phase 0 diagnostic task harness", () => {
	it("shows host telemetry, empty results and a cancellable fake task", async () => {
		const transport = createMockTransport();
		render(Diagnostics, { transport, preview: true });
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
		render(Diagnostics, { transport });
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
		render(Diagnostics, { transport });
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
		render(Diagnostics, { transport });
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
		render(Diagnostics, { transport, preview: true });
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
		render(Diagnostics, { transport, preview: true });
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

	it("exercises Phase 3 Provider presets, Generate 0-write preview, and Library tab flows", async () => {
		const transport = createMockTransport();
		render(Diagnostics, { transport, preview: true });
		expect(await screen.findByText("sess-0001")).toBeInTheDocument();

		// Provider tab quick-fill presets
		await fireEvent.click(screen.getByRole("tab", { name: "Provider & Budget" }));
		await fireEvent.click(screen.getByRole("button", { name: "Google AI Studio" }));
		expect(screen.getByLabelText("Provider kind")).toHaveValue("gemini");
		expect(screen.getByLabelText("Profile base URL")).toHaveValue("");
		expect(screen.getByLabelText("Profile default model")).toHaveValue("gemini-3-flash-preview");

		await fireEvent.click(screen.getByRole("button", { name: "OpenRouter Free" }));
		expect(screen.getByLabelText("Provider kind")).toHaveValue("openai");
		expect(screen.getByLabelText("Profile base URL")).toHaveValue("https://openrouter.ai/api/v1");
		expect(screen.getByLabelText("Profile default model")).toHaveValue("~recursive/flint-latest:free");

		await fireEvent.click(screen.getByRole("button", { name: "NVIDIA NIM" }));
		expect(screen.getByLabelText("Provider kind")).toHaveValue("openai");
		expect(screen.getByLabelText("Profile base URL")).toHaveValue("https://integrate.api.nvidia.com/v1");
		expect(screen.getByLabelText("Profile default model")).toHaveValue("qwen/qwen4-35b-a3b");

		await fireEvent.click(screen.getByRole("button", { name: "Claude" }));
		expect(screen.getByLabelText("Provider kind")).toHaveValue("claude");
		expect(screen.getByLabelText("Profile base URL")).toHaveValue("");
		expect(screen.getByLabelText("Profile default model")).toHaveValue("claude-sonnet-4-5");

		// Library tab flows
		await fireEvent.click(screen.getByRole("tab", { name: "Library" }));
		expect(await screen.findByText("lib-preset-default", { selector: "code" })).toBeInTheDocument();
		expect(screen.getByText("lib-lore-bookstore", { selector: "code" })).toBeInTheDocument();

		// Sample V2 character import
		await fireEvent.click(screen.getByRole("button", { name: "Import Sample V2 Card (Yuna)" }));
		expect(await screen.findByText(/Imported character · person=Yuna/)).toBeInTheDocument();

		// Regex preview with <think> strip
		await fireEvent.click(screen.getByRole("button", { name: "Preview Regex" }));
		expect(await screen.findByLabelText("Regex output text")).toHaveTextContent("Hello !");

		// Create story with greeting & switch swipe
		await fireEvent.click(screen.getByRole("button", { name: "Create Story with Greeting" }));
		expect(await screen.findByText(/Created story "Rainy Bookstore"/)).toBeInTheDocument();
		await fireEvent.input(screen.getByLabelText("Swipe index"), { target: { value: "1" } });
		await fireEvent.click(screen.getByRole("button", { name: "Select Swipe" }));
		expect(await screen.findByLabelText("Active greeting event")).toHaveTextContent("Rainy evening, isn't it?");

		// Generate tab: 0-write prompt preview + swipe selector
		await fireEvent.click(screen.getByRole("tab", { name: "Chat (Generate)" }));
		await fireEvent.click(screen.getByRole("button", { name: "Preview Prompt (0-write)" }));
		const previewSection = await screen.findByRole("region", { name: "Prompt Preview" });
		expect(previewSection).toHaveTextContent("prefixHash");
		expect(previewSection).toHaveTextContent("triggeredConstantLoreCount");
		expect(previewSection).toHaveTextContent("estimatedMicrousd");
	});

	it("exercises Phase 4 Memory jobs, diary privacy filter, summaries, recall preview, and Generate used-memories audit", async () => {
		const transport = createMockTransport();
		render(Diagnostics, { transport, preview: true });
		expect(await screen.findByText("sess-0001")).toBeInTheDocument();

		// Memory tab loads Phase 4 watermark, diary, and neutral summaries
		await fireEvent.click(screen.getByRole("tab", { name: "Memory" }));
		expect(await screen.findByText("lastExtractedSeq: 5")).toBeInTheDocument();
		expect(screen.getByText("lastCompressedSeq: 20")).toBeInTheDocument();
		expect(await screen.findByText(/cm-001/)).toBeInTheDocument();
		expect(await screen.findByText("Arc T2 #1-20")).toBeInTheDocument();

		// Group privacy toggle hides private cm-001
		await fireEvent.click(screen.getByLabelText("Diary group secret filter"));
		await fireEvent.click(screen.getByRole("button", { name: "List Diary" }));
		await waitFor(() => expect(screen.queryByText(/minji_birthday_gift/)).toBeNull());

		// Recall preview shows formattedBlock with open promise
		await fireEvent.click(screen.getByRole("button", { name: "Preview Recall" }));
		const formatted = await screen.findByLabelText("Recall formattedBlock");
		expect(formatted).toHaveTextContent("promise: Bookstore meeting");

		// Trigger extraction job and verify completion notice
		await fireEvent.input(screen.getByLabelText("Extract startSeq"), { target: { value: "6" } });
		await fireEvent.input(screen.getByLabelText("Extract endSeq"), { target: { value: "8" } });
		await fireEvent.click(screen.getByRole("button", { name: "Start Extraction" }));
		expect(await screen.findByText(/Extract complete #6-8/, {}, { timeout: 2000 })).toBeInTheDocument();

		// Generate tab: Used Memories (Audit) lookup for event seq 2
		await fireEvent.click(screen.getByRole("tab", { name: "Chat (Generate)" }));
		await fireEvent.click(screen.getByRole("button", { name: "Used Memories (Audit)" }));
		const auditSection = await screen.findByRole("region", { name: "Used Memories Audit" });
		expect(await waitFor(() => {
			expect(auditSection).toHaveTextContent("world_fact");
			expect(auditSection).toHaveTextContent("promise: Bookstore meetup at 5pm");
			expect(auditSection).toHaveTextContent("2026-11-20");
			return auditSection;
		})).toBeInTheDocument();
	});

	it("mounts Phase 5 Surfaces & Schedule tab and exercises Era skin, threads, handoff, ReadView, and scheduler controls", async () => {
		const transport = createMockTransport();
		render(Diagnostics, { transport, preview: true });
		expect(await screen.findByText("sess-0001")).toBeInTheDocument();

		await fireEvent.click(screen.getByRole("tab", { name: "Surfaces & Schedule" }));
		const threadsRegion = await screen.findByRole("region", { name: "Threads" });
		expect(await waitFor(() => {
			expect(threadsRegion).toHaveTextContent("Yuna DM");
			expect(threadsRegion).toHaveTextContent("unread=1");
			return threadsRegion;
		})).toBeInTheDocument();

		// Switch era skin and verify notice
		await fireEvent.change(screen.getByLabelText("Era skin"), { target: { value: "fantasy_scroll" } });
		await fireEvent.click(screen.getByRole("button", { name: "Apply Era Skin" }));
		expect(await screen.findByText(/Era skin set to fantasy_scroll/)).toBeInTheDocument();

		// Preview S2 handoff (0 writes)
		await fireEvent.click(screen.getByRole("button", { name: "Preview Handoff" }));
		const handoffRegion = await screen.findByRole("region", { name: "S2 Handoff" });
		expect(await waitFor(() => {
			expect(handoffRegion).toHaveTextContent("PREVIEW");
			expect(handoffRegion).toHaveTextContent("Eligible preview events: 1");
			return handoffRegion;
		})).toBeInTheDocument();

		// Trigger S12 busy-wake and verify scheduled event list updates
		await fireEvent.click(screen.getByRole("button", { name: "Trigger Busy-Wake" }));
		const schedRegion = await screen.findByRole("region", { name: "S12 Proactive Scheduler" });
		expect(await waitFor(() => {
			expect(schedRegion).toHaveTextContent("delayed_reply");
			expect(schedRegion).toHaveTextContent("nudges=1");
			return schedRegion;
		})).toBeInTheDocument();
	});

	it("mounts Phase 6 Sync & Backup tab and exercises sync run, conflict resolution, blob round-trip, and backup restore guard", async () => {
		const transport = createMockTransport();
		render(Diagnostics, { transport, preview: true });
		expect(await screen.findByText("sess-0001")).toBeInTheDocument();

		await fireEvent.click(screen.getByRole("tab", { name: "Sync & Backup" }));
		const statusRegion = await screen.findByRole("region", { name: "Sync Status Summary" });
		expect(await waitFor(() => {
			expect(statusRegion).toHaveTextContent("dev-00000000-0000-4000-8000-000000000001");
			expect(statusRegion).toHaveTextContent("a1b2c3d4e5f60708");
			return statusRegion;
		})).toBeInTheDocument();

		// Start sync and wait for outcome readout
		await fireEvent.click(screen.getByRole("button", { name: "Start Sync" }));
		const outcomeBox = await screen.findByLabelText("Last sync outcome", {}, { timeout: 2000 });
		expect(outcomeBox).toHaveTextContent("sync-run-");
		expect(outcomeBox).toHaveTextContent("eventsMerged=");

		// Resolve seeded conflict
		const conflictRegion = screen.getByRole("region", { name: "Conflict Review" });
		expect(conflictRegion).toHaveTextContent("conflict-001");
		await fireEvent.click(screen.getByRole("button", { name: "Mark Resolved" }));
		expect(await screen.findByText(/Resolved conflict-001/)).toBeInTheDocument();

		// Blob Put -> Get round-trip
		await fireEvent.click(screen.getByRole("button", { name: "Put Blob" }));
		expect(await screen.findByLabelText("Last stored blob record")).toHaveTextContent("text/plain");
		await fireEvent.click(screen.getByRole("button", { name: "Get Blob" }));
		expect(await screen.findByLabelText("Retrieved blob data")).toHaveTextContent("Hello E2EE blob round-trip!");

		// Backup Export -> Inspect -> Replace guard
		await fireEvent.input(screen.getByLabelText("Backup archive path"), { target: { value: "C:/Backups/ui-smoke.scbackup" } });
		await fireEvent.input(screen.getByLabelText("Backup passphrase"), { target: { value: "ui-secret" } });
		await fireEvent.click(screen.getByRole("button", { name: "Export Backup" }));
		expect(await screen.findByText(/Exported C:\/Backups\/ui-smoke\.scbackup/)).toBeInTheDocument();

		await fireEvent.click(screen.getByRole("button", { name: "Inspect Backup" }));
		const manifestBox = await screen.findByLabelText("Backup manifest");
		expect(manifestBox).toHaveTextContent("valid=true");
		expect(manifestBox).toHaveTextContent("encrypted=true");

		await fireEvent.change(screen.getByLabelText("Backup restore mode"), { target: { value: "replace" } });
		const restoreBtn = screen.getByRole("button", { name: "Restore Backup" });
		expect(restoreBtn).toBeDisabled();
		await fireEvent.click(screen.getByLabelText("Confirm replace database"));
		expect(restoreBtn).toBeEnabled();
		await fireEvent.click(restoreBtn);
		expect(await screen.findByLabelText("Last restore result")).toHaveTextContent("mode=replace");
	});
});
