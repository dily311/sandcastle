import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type { TaskSnapshotV1_Serialize as Snapshot } from "./bindings";
import { createMockTransport, fixtures } from "./ipc/mockTransport";
import { createTaskStore } from "./taskStore.svelte";

const running = "task-running-1";
const risky = "task-interrupted-risky";
const large = "9007199254740992";
const larger = "9007199254740993";
const spec = {
	specVersion: 1, scopeKey: "",
	behavior: { kind: "hangUntilCancel", cooperative: true, dispatchFirst: false },
} as const;

function progress(progressSeq: string, attemptId = "att-3", databaseId = "db-0001") {
	return {
		kind: "progressUpdated" as const, databaseId,
		progress: { ...fixtures.snapshot.activeProgress[0], attemptId, progressSeq, cumulativeText: "live" },
	};
}

function completed() {
	const snapshot = structuredClone(fixtures.snapshot);
	snapshot.revision = "13";
	snapshot.activeProgress = [];
	const task = snapshot.tasks[2];
	task.status = "completed";
	task.version = "3";
	task.activeAttemptId = null;
	task.attempts[0].status = "completed";
	return snapshot;
}

let store: ReturnType<typeof createTaskStore>;
function setup(initial?: Parameters<typeof createMockTransport>[0], bufferLimit?: number) {
	const transport = createMockTransport(initial);
	store = createTaskStore(transport, { bufferLimit });
	return transport;
}

beforeEach(() => { vi.useFakeTimers(); });
afterEach(() => {
	store?.destroy();
	vi.restoreAllMocks();
	vi.useRealTimers();
});

describe("snapshot reconciliation", () => {
	it("subscribes first, buffers progress, coalesces reads and rejects stale 64-bit cursors", async () => {
		const transport = setup();
		const listen = vi.spyOn(transport.events.taskEvent, "listen");
		let release!: (value: Snapshot) => void;
		const first = new Promise<Snapshot>(resolve => { release = resolve; });
		const read = vi.spyOn(transport.commands, "taskSnapshotV1").mockReturnValueOnce(first);
		const start = store.start();
		await vi.advanceTimersByTimeAsync(0);
		expect(listen).toHaveBeenCalledBefore(read);
		transport.emit(progress(larger));
		expect(store.resync()).toBe(store.resync());
		expect(read).toHaveBeenCalledTimes(1);
		const snapshot = structuredClone(fixtures.snapshot);
		snapshot.revision = larger;
		snapshot.tasks[2].version = larger;
		release(snapshot);
		await start;
		expect(store.snapshot?.revision).toBe(larger);
		expect(store.progress.get(running)?.progressSeq).toBe(larger);

		transport.emit(progress(large));
		read.mockResolvedValueOnce({ ...completed(), revision: large });
		await store.resync();
		expect(store.snapshot?.revision).toBe(larger);
		expect(store.progress.get(running)?.progressSeq).toBe(larger);
		read.mockResolvedValueOnce({ ...completed(), revision: larger });
		await store.resync();
		expect(store.snapshot?.tasks[2].version).toBe(larger);
	});

	it("rechecks once for newer buffered lifecycle events and for overflow", async () => {
		const transport = setup(undefined, 1);
		const read = vi.spyOn(transport.commands, "taskSnapshotV1")
			.mockImplementationOnce(async () => {
				transport.emit(fixtures.events[0]);
				return fixtures.snapshot;
			})
			.mockResolvedValueOnce(completed());
		await store.start();
		expect(read).toHaveBeenCalledTimes(2);
		expect(store.snapshot?.revision).toBe("13");
		transport.emit(fixtures.events[0]);
		expect(store.syncing).toBe(false);
		read.mockImplementationOnce(async () => {
			transport.emit(progress("5"));
			transport.emit(progress("6"));
			return completed();
		}).mockResolvedValueOnce(completed());
		await store.resync();
		expect(read).toHaveBeenCalledTimes(4);
	});

	it("drains valid events even when the pending read was stale", async () => {
		const transport = setup();
		await store.start();
		const read = vi.spyOn(transport.commands, "taskSnapshotV1").mockImplementationOnce(async () => {
			transport.emit(fixtures.events[0]);
			return { ...fixtures.snapshot, revision: "11" };
		}).mockResolvedValueOnce(completed());
		await store.resync();
		expect(read).toHaveBeenCalledTimes(2);
		expect(store.snapshot?.revision).toBe("13");
	});

	it("resets the cursor and progress on database change, ignoring buffered old DB events", async () => {
		const transport = setup();
		await store.start();
		transport.emit(progress(larger));
		const replacement = { ...fixtures.snapshot, databaseId: "db-new", revision: "1" };
		const read = vi.spyOn(transport.commands, "taskSnapshotV1").mockImplementation(async () => {
			transport.emit(progress(larger));
			transport.emit(fixtures.events[0]);
			return replacement;
		});
		transport.emit({ ...fixtures.events[0], databaseId: "db-new" });
		await store.resync();
		expect(read).toHaveBeenCalledTimes(1);
		expect(store.snapshot).toEqual(replacement);
		expect(store.progress.get(running)?.progressSeq).toBe("3");
		transport.emit(progress("8"));
		expect(store.progress.get(running)?.progressSeq).toBe("3");
		transport.emit(progress("4", "att-3", "db-new"));
		expect(store.progress.get(running)?.progressSeq).toBe("4");
	});

	it("repairs a lost final event via the two-second revision poll, then stops active polling", async () => {
		const transport = setup();
		const heartbeat = vi.spyOn(transport.commands, "diagHeartbeatV1");
		const poll = vi.spyOn(transport.commands, "taskRevisionV1");
		await store.start();
		const final = completed();
		poll.mockResolvedValue(final);
		vi.spyOn(transport.commands, "taskSnapshotV1").mockResolvedValue(final);
		vi.spyOn(transport.commands, "healthV1").mockResolvedValue({ ...fixtures.healthStates.ready, activeWorkers: 0 });
		await vi.advanceTimersByTimeAsync(1999);
		expect(poll).not.toHaveBeenCalled();
		await vi.advanceTimersByTimeAsync(1);
		expect(store.snapshot?.tasks[2].status).toBe("completed");
		expect(store.progress.size).toBe(0);
		expect(heartbeat.mock.calls).toEqual([[true], [false]]);
		await vi.advanceTimersByTimeAsync(2000);
		expect(poll).toHaveBeenCalledTimes(1);
		store.destroy();
		transport.emit({ ...fixtures.events[0], databaseId: "new" });
		await vi.advanceTimersByTimeAsync(2000);
		expect(heartbeat).toHaveBeenCalledTimes(3);
		expect(store.syncing).toBe(false);
	});

	it("polls independently of a stalled log read and accepts a lower revision from a new database", async () => {
		const { commands } = setup();
		await store.start();
		const replacement = { ...fixtures.snapshot, revision: "0", databaseId: "replacement", tasks: [], activeProgress: [] };
		vi.spyOn(commands, "diagTailV1").mockReturnValue(new Promise(() => {}));
		vi.spyOn(commands, "taskRevisionV1").mockResolvedValue(replacement);
		vi.spyOn(commands, "taskSnapshotV1").mockResolvedValue(replacement);
		await vi.advanceTimersByTimeAsync(2000);
		expect(store.snapshot).toEqual(replacement);
		expect(store.progress.size).toBe(0);
	});

	it("keeps the newest progress only for the current running attempt", async () => {
		const transport = setup();
		await store.start();
		transport.emit(progress(large));
		transport.emit(progress(larger));
		await store.resync();
		expect(store.progress.get(running)?.progressSeq).toBe(larger);
		const resumed = structuredClone(fixtures.snapshot);
		resumed.revision = "15";
		resumed.tasks[2].activeAttemptId = "retry";
		resumed.tasks[2].version = "5";
		vi.spyOn(transport.commands, "taskSnapshotV1").mockResolvedValue(resumed);
		await store.resync();
		transport.emit(progress(larger));
		expect(store.progress.size).toBe(0);
		transport.emit(progress("1", "retry"));
		expect(store.progress.get(running)?.progressSeq).toBe("1");
	});

	it.each(["completed", "cancelled"] as const)("ignores stale progress after %s", async status => {
		const transport = setup();
		await store.start();
		const final = completed();
		final.tasks[2].status = status;
		final.activeProgress = fixtures.snapshot.activeProgress;
		vi.spyOn(transport.commands, "taskSnapshotV1").mockResolvedValue(final);
		transport.emit(fixtures.events[0]);
		await store.resync();
		transport.emit(fixtures.events[1]);
		expect(store.progress.size).toBe(0);
		expect(store.snapshot?.tasks[2].status).toBe(status);
	});
});

describe("commands and diagnostics", () => {
	it("streams checkpoints without advancing task version and clears progress on completion", async () => {
		setup();
		await store.start();
		await store.submit("stream", {
			...spec, behavior: { kind: "stream", chunks: ["a", "b"], chunkDelayMs: 100, dispatchBeforeChunk: 0 },
		});
		const task = store.snapshot!.tasks[0];
		await vi.advanceTimersByTimeAsync(200);
		expect(store.progress.get(task.id)?.cumulativeText).toBe("ab");
		expect(store.snapshot?.tasks[0]).toMatchObject({
			version: task.version, hasUnresolvedEffect: true,
			attempts: [{ checkpointSeq: "2", checkpointText: "ab" }],
		});
		await vi.advanceTimersByTimeAsync(100);
		expect(store.snapshot?.tasks[0]).toMatchObject({ status: "completed", resultText: "ab", hasUnresolvedEffect: false });
		expect(store.progress.has(task.id)).toBe(false);
	});

	it("records worker panic and preserves dispatch uncertainty on failure", async () => {
		setup();
		await store.start();
		await store.submit("panic", {
			...spec, behavior: { kind: "panic", delayMs: 1, message: "worker crashed", dispatchFirst: true },
		});
		await vi.advanceTimersByTimeAsync(1);
		await store.refreshHealthAndDiag();
		expect(store.diag?.panicCount).toBe(1);
		expect(store.diag?.entries.at(-1)?.message).toBe("worker crashed");
		expect(store.snapshot?.tasks[0]).toMatchObject({ status: "failed", hasUnresolvedEffect: true });
	});

	it("resyncs after versionConflict and reports the current version", async () => {
		const { commands } = setup();
		await store.start();
		vi.spyOn(commands, "taskCancelV1").mockResolvedValue(fixtures.cancelOutcomes.versionConflict);
		const read = vi.spyOn(commands, "taskSnapshotV1").mockResolvedValue(completed());
		await store.cancel(running, "2");
		expect(read).toHaveBeenCalledOnce();
		expect(store.notice).toMatch(/version conflict.*v5/i);
		expect(store.snapshot?.revision).toBe("13");
	});

	it("guards risky retries in the store and mock, retaining risk across attempts and cancellation", async () => {
		const { commands } = setup();
		await store.start();
		const resume = vi.spyOn(commands, "taskResumeV1");
		await store.resume(risky, "4", false);
		expect(resume).not.toHaveBeenCalled();
		expect(store.notice).toContain(fixtures.errors.riskAckRequired.code);
		await expect(commands.taskResumeV1(risky, "4", false)).rejects.toEqual(fixtures.errors.riskAckRequired);
		await store.resume(risky, "4", true);
		expect(store.snapshot?.tasks[1].attempts).toHaveLength(2);
		await store.cancel(risky, "6");
		expect(store.snapshot?.tasks[1]).toMatchObject({ status: "cancelled", hasUnresolvedEffect: true });
	});

	it("dismisses without retry and retains the original unresolved dispatch", async () => {
		setup();
		await store.start();
		await store.dismiss(risky, "4");
		expect(store.snapshot?.tasks[1]).toMatchObject({
			status: "cancelled", hasUnresolvedEffect: true, attempts: [{ dispatchState: "may_have_dispatched" }],
		});
	});

	it("preserves empty strings and nulls, deduplicates identical requests and flags conflicting input", async () => {
		setup();
		await store.start();
		expect(store.snapshot).toEqual(fixtures.snapshot);
		await store.submit("fixed", spec);
		await store.submit("fixed", { behavior: spec.behavior, scopeKey: "", specVersion: 1 });
		expect(store.notice).toMatch(/deduplicated/i);
		await store.submit("fixed", { ...spec, scopeKey: "other" });
		expect(store.notice).toContain(fixtures.errors.idempotencyConflict.code);
		expect(store.snapshot?.tasks).toHaveLength(4);
	});

	it.each(["initializationFailed", "degraded"] as const)("keeps telemetry readable during %s", async phase => {
		const health = fixtures.healthStates[phase];
		const { commands } = setup({ health });
		await store.start();
		expect(store.available).toBe(false);
		expect(store.health?.lifecycleState).toEqual(health.lifecycleState);
		expect(store.error).toContain(fixtures.errors.engineUnavailable.code);
		await commands.diagReportFrontendErrorV1({ kind: "window.error", message: "test" });
		await store.submit("unavailable", spec);
		expect(store.notice).toContain(fixtures.errors.engineUnavailable.code);
		expect(store.diag?.entries.at(-1)?.message).toBe("test");
		expect(store.snapshot).toBeNull();
	});

	it("recovers from a transient engine outage without replaying the failed action", async () => {
		const { commands } = setup();
		await store.start();
		const submit = vi.spyOn(commands, "taskSubmitV1").mockRejectedValueOnce(fixtures.errors.engineUnavailable);
		await store.submit("lost", spec);
		expect(store.available).toBe(false);
		expect(store.diag?.entries).toHaveLength(1);
		await vi.advanceTimersByTimeAsync(2000);
		expect(store.available).toBe(true);
		expect(submit).toHaveBeenCalledOnce();
	});
});

describe("visibility epoch", () => {
	const at = (epoch: string, revision = "12") => ({ ...structuredClone(fixtures.snapshot), revision, visibilityEpoch: epoch });

	it("drops pushed events of an older epoch and lets go of everything on a newer one before reading again", async () => {
		const transport = createMockTransport();
		const seen: string[] = [];
		store = createTaskStore(transport, { onVisibility: epoch => void seen.push(epoch) });
		const read = vi.spyOn(transport.commands, "taskSnapshotV1").mockResolvedValue(at("5"));
		await store.start();
		expect(store.visibilityEpoch).toBe("5");
		expect(store.progress.get(running)?.progressSeq).toBe("3");

		transport.emit({ ...progress("9"), visibilityEpoch: "4" });
		expect(store.progress.get(running)?.progressSeq).toBe("3");

		let release!: (value: Snapshot) => void;
		read.mockReturnValueOnce(new Promise(done => (release = done)));
		transport.emit({ ...fixtures.events[0], visibilityEpoch: "6" });
		expect(seen).toEqual(["5", "6"]);
		expect(store.snapshot).toBeNull();
		expect(store.progress.size).toBe(0);
		// A progress event of the new epoch waits for the fresh, allowed list of tasks.
		transport.emit({ ...progress("10"), visibilityEpoch: "6" });
		expect(store.progress.size).toBe(0);
		release({ ...at("6", "13"), tasks: [], activeProgress: [] });
		await store.resync();
		expect(store.snapshot?.revision).toBe("13");
		expect(store.progress.size).toBe(0);
	});

	it("does not take in a read that began under the old epoch", async () => {
		const transport = createMockTransport();
		store = createTaskStore(transport);
		const read = vi.spyOn(transport.commands, "taskSnapshotV1").mockResolvedValue(at("5"));
		await store.start();
		let late!: (value: Snapshot) => void;
		read.mockReturnValueOnce(new Promise(done => (late = done))).mockResolvedValue({ ...at("6", "20"), tasks: [], activeProgress: [] });
		const old = store.resync();
		await vi.advanceTimersByTimeAsync(0);
		expect(read).toHaveBeenCalledTimes(2);
		expect(store.advanceVisibilityEpoch("6")).toBe(true);
		await store.resync();
		expect(store.snapshot).toMatchObject({ revision: "20", tasks: [] });
		late(at("5", "19"));
		await old;
		expect(store.snapshot).toMatchObject({ revision: "20", tasks: [] });
		expect(store.advanceVisibilityEpoch("6")).toBe(false);
	});

	it("rejects a snapshot older than what was already seen", async () => {
		const transport = createMockTransport();
		store = createTaskStore(transport);
		vi.spyOn(transport.commands, "taskSnapshotV1").mockResolvedValueOnce(at("5")).mockResolvedValue({ ...at("3", "30"), tasks: [] });
		await store.start();
		await store.resync();
		expect(store.snapshot?.visibilityEpoch).toBe("5");
	});
});
