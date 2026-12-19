import type {
	DiagTailV1_Serialize as DiagTail,
	FakeTaskSpecV1_Deserialize as Spec,
	HealthSnapshotV1_Serialize as Health,
	ProgressSnapshotV1_Serialize as Progress,
	RevisionSnapshotV1,
	TaskEventV1_Serialize as TaskEvent,
	TaskSnapshotV1_Serialize as Snapshot,
} from "$/lib/bindings";
import type { TaskTransport } from "./ipc/transport";

interface Options {
	pollMs?: number;
	bufferLimit?: number;
}

function describeError(error: unknown) {
	if (error && typeof error === "object" && "message" in error) {
		return ("code" in error ? error.code + " · " : "") + String(error.message);
	}
	return String(error);
}

export function createTaskStore({ commands, events }: TaskTransport, options: Options = {}) {
	let snapshot = $state.raw<Snapshot | null>(null);
	let progress = $state.raw(new Map<string, Progress>());
	let health = $state.raw<Health | null>(null);
	let diag = $state.raw<DiagTail | null>(null);
	let notice = $state("");
	let engineError = $state("");
	let healthError = $state("");
	let diagError = $state("");
	let listenerError = $state("");
	let syncInFlight = $state.raw<Promise<void> | null>(null);
	let refreshInFlight: Promise<void> | null = null;
	let unlisten: (() => void) | undefined;
	let timer: ReturnType<typeof setInterval> | undefined;
	let disposed = false;
	let polling = false;
	let needsSnapshot = true;
	let followUp = false;
	let subscription: Promise<void> | undefined;
	const buffered: TaskEvent[] = [];

	function newer(cursor: RevisionSnapshotV1) {
		return !snapshot || cursor.databaseId !== snapshot.databaseId ||
			BigInt(cursor.revision) > BigInt(snapshot.revision);
	}

	function merge(update: Progress) {
		const task = snapshot?.tasks.find(t => t.id === update.taskId);
		if (task?.status !== "running" || task.activeAttemptId !== update.attemptId) return;
		const cached = progress.get(task.id);
		if (cached && BigInt(update.progressSeq) <= BigInt(cached.progressSeq)) return;
		progress = new Map(progress).set(task.id, update);
	}

	function stale(incoming: Snapshot) {
		if (!snapshot || snapshot.databaseId !== incoming.databaseId) return false;
		if (BigInt(incoming.revision) < BigInt(snapshot.revision)) return true;
		const versions = new Map(snapshot.tasks.map(task => [task.id, BigInt(task.version)]));
		return incoming.tasks.some(t => BigInt(t.version) < (versions.get(t.id) ?? 0n));
	}

	function reconcile(incoming: Snapshot) {
		const switched = snapshot && incoming.databaseId !== snapshot.databaseId;
		needsSnapshot = stale(incoming);
		if (!needsSnapshot) {
			const cached = progress;
			snapshot = incoming;
			progress = new Map();
			if (!switched) {
				for (const update of cached.values()) merge(update);
			}
			for (const update of incoming.activeProgress) merge(update);
			engineError = "";
		}

		// Even a rejected read can have valid events waiting behind it.
		for (const event of buffered) {
			if (switched && event.databaseId !== snapshot?.databaseId) continue;
			if (event.kind === "lifecycleChanged") {
				if (newer(event)) followUp = true;
			} else if (event.databaseId === snapshot?.databaseId) {
				merge(event.progress);
			}
		}
		buffered.length = 0;
	}

	function onEvent(event: TaskEvent) {
		if (disposed) return;
		if (syncInFlight || !snapshot) {
			if (buffered.length < (options.bufferLimit ?? 256)) buffered.push(event);
			else followUp = true;
			if (!syncInFlight) void resync();
		} else if (event.kind === "lifecycleChanged") {
			if (newer(event)) void resync();
		} else if (event.databaseId === snapshot.databaseId) {
			merge(event.progress);
		}
	}

	async function subscribe() {
		try {
			unlisten = await events.taskEvent.listen(({ payload }) => onEvent(payload));
			if (disposed) unlisten();
		} catch (error) {
			listenerError = "Event subscription failed · " + describeError(error);
		}
	}

	function resync(): Promise<void> {
		if (disposed) return Promise.resolve();
		if (syncInFlight) return syncInFlight;
		// Assign the lock before invoking IPC, including synchronously firing test transports.
		syncInFlight = Promise.resolve().then(async () => {
			try {
				await (subscription ??= subscribe());
				if (disposed) return;
				do {
					const incoming = await commands.taskSnapshotV1();
					if (disposed) return;
					reconcile(incoming);
					if (!followUp) break;
					followUp = false;
				} while (!disposed);
			} catch (error) {
				needsSnapshot = true;
				engineError = describeError(error);
			} finally {
				syncInFlight = null;
			}
		});
		return syncInFlight;
	}

	function refreshHealthAndDiag() {
		if (refreshInFlight) return refreshInFlight;
		refreshInFlight = Promise.all([
			commands.healthV1().then(value => {
				if (health && value.lifecycleState.phase === "ready" && health.lifecycleState.phase !== "ready") {
					needsSnapshot = true;
				}
				health = value;
				healthError = "";
				if (health.databaseId && snapshot && health.databaseId !== snapshot.databaseId) {
					needsSnapshot = true;
				}
			}).catch(error => { healthError = describeError(error); }),
			commands.diagTailV1(30).then(value => {
				diag = value;
				diagError = "";
			}).catch(error => { diagError = describeError(error); }),
		]).then(() => { refreshInFlight = null; });
		return refreshInFlight;
	}

	async function poll() {
		if (polling || disposed || syncInFlight) return;
		if (health && health.lifecycleState.phase !== "ready") return;
		if (needsSnapshot || !snapshot) return resync();
		if (!health?.activeWorkers && !health?.pendingCount && !listenerError &&
			!snapshot.tasks.some(t => t.status === "pending" || t.status === "running")) return;
		polling = true;
		try {
			if (newer(await commands.taskRevisionV1())) await resync();
		} catch (error) {
			engineError = describeError(error);
			needsSnapshot = true;
		} finally {
			polling = false;
		}
	}

	async function start() {
		if (timer !== undefined || disposed) return;
		void commands.diagHeartbeatV1(true).catch(() => {});
		const telemetry = refreshHealthAndDiag();
		timer = setInterval(() => {
			void commands.diagHeartbeatV1(false).catch(() => {});
			void refreshHealthAndDiag();
			void poll();
		}, options.pollMs ?? 2000);
		await Promise.all([telemetry, resync()]);
	}

	function destroy() {
		disposed = true;
		clearInterval(timer);
		unlisten?.();
		unlisten = undefined;
		buffered.length = 0;
	}

	async function act(command: () => Promise<string>) {
		notice = "";
		try {
			notice = await command();
			// The current read may predate the write, even if its event was lost.
			if (syncInFlight) followUp = true;
			await resync();
		} catch (error) {
			notice = describeError(error);
			if (notice.includes("TASK_ENGINE_UNAVAILABLE")) {
				engineError = notice;
				needsSnapshot = true;
				await refreshHealthAndDiag();
			}
		}
	}

	return {
		get health() { return health; },
		get diag() { return diag; },
		get snapshot() { return snapshot; },
		get progress() { return progress; },
		get notice() { return notice; },
		get error() { return [engineError, healthError, diagError, listenerError].filter(Boolean).join(" · "); },
		get syncing() { return !!syncInFlight; },
		get available() { return health?.lifecycleState.phase === "ready" && !!snapshot && !engineError; },
		start, destroy, refreshHealthAndDiag, resync,
		submit: (requestId: string, spec: Spec) => act(async () => {
			const result = await commands.taskSubmitV1(requestId, spec);
			return (result.deduplicated ? "Deduplicated " : "Submitted ") + result.task.requestId;
		}),
		cancel: (id: string, version: string) => act(async () => {
			const result = await commands.taskCancelV1(id, version);
			return result.outcome === "versionConflict"
				? "Version conflict · " + id + " is " + result.currentStatus + " at v" + result.currentVersion
				: id + " · " + result.outcome;
		}),
		resume(id: string, version: string, acknowledgeRisk: boolean) {
			if (!acknowledgeRisk && snapshot?.tasks.find(t => t.id === id)?.hasUnresolvedEffect) {
				notice = "TASK_RISK_ACKNOWLEDGMENT_REQUIRED · Acknowledge the unresolved effect before resuming.";
				return Promise.resolve();
			}
			return act(async () => {
				await commands.taskResumeV1(id, version, acknowledgeRisk);
				return "Resumed " + id;
			});
		},
		dismiss: (id: string, version: string) => act(async () => {
			await commands.taskDismissV1(id, version);
			return "Dismissed " + id;
		}),
	};
}
